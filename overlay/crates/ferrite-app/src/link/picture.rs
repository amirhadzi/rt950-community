//! Bluetooth upload into send slot zero. The header sector is erased first and a valid
//! header is published only after the stored pixels match the sender's CRC.
use crate::data::{Data, DataWrite};
use ferrite_core::link::{data::{PROGRAM_MAX, SECTOR}, Status};
use ferrite_core::sstv::{self, Header, KIND_SEND, LINES, PIXELS, ROW_LEN, SLOT_LEN};

const SECTORS: u16 = (SLOT_LEN / SECTOR) as u16;
const BYTES: u32 = (LINES * ROW_LEN) as u32;
const END: u16 = SECTORS + (BYTES / PROGRAM_MAX as u32) as u16;

pub(super) struct Upload {
    next: u16, // 0 idle, 1..40 erase, 41..2600 program, 2601 commit
    touched: u32,
}

impl Upload {
    pub const fn new() -> Self { Self { next: 0, touched: 0 } }
    pub fn active(&self) -> bool { self.next != 0 }
    pub fn expire(&mut self, now: u32) {
        if now.wrapping_sub(self.touched) >= 30_000 { self.next = 0; }
    }

    #[inline(never)]
    pub fn step(&mut self, d: &dyn Data, p: &[u8], now: u32) -> Status {
        if p == [3] { self.next = 0; return Status::Ok; }
        if !matches!(d.layout_found(), 0 | 3) || d.write_failed() { return Status::Refused; }
        if d.busy() { return Status::Busy; }
        let base = sstv::slot_addr(0);
        let (write, next) = match p {
            [0] => (DataWrite::Erase(base), 1),
            [1, lo, hi, payload @ ..] => {
                let n = u16::from_le_bytes([*lo, *hi]);
                if n == 0 || n >= END { return Status::BadArg; }
                let w = if n < SECTORS && payload.is_empty() {
                    DataWrite::Erase(base + u32::from(n) * SECTOR)
                } else if n >= SECTORS && payload.len() == PROGRAM_MAX {
                    let mut bytes = [0; PROGRAM_MAX];
                    bytes.copy_from_slice(payload);
                    DataWrite::Program { addr: base + PIXELS + u32::from(n - SECTORS) * PROGRAM_MAX as u32, len: PROGRAM_MAX as u8, bytes }
                } else { return Status::BadArg };
                // A lost acknowledgement can repeat the last step. Final readback covers its contents.
                if self.next == n + 1 { self.touched = now; return Status::Ok; }
                if self.next != n { return Status::BadArg; }
                (w, n + 1)
            }
            [2, a, b, c, e, title @ ..] if self.next == END && title.len() <= 16 => {
                if !title.iter().all(|v| (32..=126).contains(v)) { return Status::BadArg; }
                let crc = u32::from_le_bytes([*a, *b, *c, *e]);
                if d.data_crc(base + PIXELS, BYTES) != Some(crc) { return Status::Invalid; }
                let mut name = [0; 16];
                name[..title.len()].copy_from_slice(title);
                let bytes = Header { kind: KIND_SEND, vis: 0, complete: true, lines: Some(LINES as u16),
                    utc: 0, freq: 0, name, seq: crc }.encode();
                (DataWrite::Program { addr: base, len: bytes.len() as u8, bytes }, 0)
            }
            _ => return Status::BadArg,
        };
        if !d.picture_write(write) { return Status::Busy; }
        self.next = next;
        self.touched = now;
        Status::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    struct Flash(RefCell<std::vec::Vec<u8>>);
    impl Data for Flash {
        fn picture_write(&self, write: DataWrite) -> bool {
            let mut chip = self.0.borrow_mut();
            let base = sstv::slot_addr(0);
            match write {
                DataWrite::Erase(a) => chip[(a-base) as usize..][..SECTOR as usize].fill(255),
                DataWrite::Program {addr, len, bytes} => {
                    for (old, b) in chip[(addr-base) as usize..][..len as usize].iter_mut().zip(bytes) { *old &= b; }
                }
                _ => panic!("unexpected flash operation"),
            }
            true
        }
        fn data_crc(&self, addr: u32, len: u32) -> Option<u32> {
            assert_eq!((addr, len), (sstv::slot_addr(0) + PIXELS, BYTES));
            assert!(self.0.borrow()[PIXELS as usize..].iter().all(|&b| b == 0x53));
            Some(0x12345678)
        }
    }

    #[test]
    fn bluetooth_send_picture_commit() {
        let flash = Flash(RefCell::new(std::vec![0; SLOT_LEN as usize]));
        let mut up = Upload::new();
        assert_eq!(up.step(&flash, &[1,1,0], 0), Status::BadArg);
        assert_eq!(up.step(&flash, &[0], 0), Status::Ok);
        assert_eq!(up.step(&flash, &[1,2,0], 0), Status::BadArg);
        for n in 1..END {
            let mut p = std::vec![1, n as u8, (n >> 8) as u8];
            if n >= SECTORS { p.resize(3 + PROGRAM_MAX, 0x53); }
            assert_eq!(up.step(&flash, &p, 1), Status::Ok);
            assert_eq!(up.step(&flash, &p, 2), Status::Ok);
        }
        assert_eq!(up.step(&flash, &[2,0,0,0,0], 3), Status::Invalid);
        assert_eq!(&flash.0.borrow()[..4], &[255; 4]);
        assert_eq!(up.step(&flash, &[2,0x78,0x56,0x34,0x12,b'A'], 4), Status::Ok);
        let h = Header::decode(flash.0.borrow()[..64].try_into().unwrap()).unwrap();
        assert_eq!((h.kind,h.lines,h.seq), (KIND_SEND,Some(256),0x12345678));
        assert!(!up.active());
        assert_eq!(up.step(&flash, &[0], 5), Status::Ok);
        up.expire(30_005);
        assert_eq!(up.step(&flash, &[1,1,0], 30_006), Status::BadArg);
    }
}
