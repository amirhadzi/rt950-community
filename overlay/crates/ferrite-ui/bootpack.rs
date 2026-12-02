//! Build-time packing of the operator's existing palette and indexed RLE byte stream.
use std::{cmp::Reverse, collections::BinaryHeap};

const WIDTHS: usize = 16;

pub fn pack(image: &[u8]) -> Vec<u8> {
    let (palette, runs) = image.split_at(32);
    let compressed = huffman(runs).filter(|body| body.len() < runs.len());
    let body = compressed.as_deref().unwrap_or(runs);
    let mut out = palette.to_vec();
    out.extend_from_slice(b"RT95IDX1");
    out.extend_from_slice(&(runs.len() as u32).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.push(u8::from(compressed.is_some()));
    out.extend_from_slice(body);
    out
}

fn huffman(runs: &[u8]) -> Option<Vec<u8>> {
    let mut frequencies = [0u32; 256];
    for &symbol in runs {
        frequencies[usize::from(symbol)] += 1;
    }
    // A weight of at least one gives every byte a code. Node number breaks ties reproducibly.
    let mut heap: BinaryHeap<_> = frequencies.iter().enumerate()
        .map(|(i, &f)| Reverse((f.max(1), i))).collect();
    let mut parents = [0; 510];
    for node in 256..511 {
        let Reverse((wa, a)) = heap.pop().unwrap();
        let Reverse((wb, b)) = heap.pop().unwrap();
        parents[a] = node;
        parents[b] = node;
        heap.push(Reverse((wa + wb, node)));
    }
    let mut lengths = [0usize; 256];
    let mut counts = [0u16; WIDTHS];
    for (symbol, width) in lengths.iter_mut().enumerate() {
        let mut node = symbol;
        while node < 510 {
            *width += 1;
            node = parents[node];
        }
        if *width > WIDTHS {
            return None;
        }
        counts[*width - 1] += 1;
    }
    let mut symbols: Vec<u8> = (0..=255).collect();
    symbols.sort_by_key(|&b| (lengths[usize::from(b)], b));
    let mut codes = [0u32; 256];
    let (mut next, mut previous_width) = (0u32, 0);
    for &symbol in &symbols {
        let i = usize::from(symbol);
        next <<= lengths[i] - previous_width;
        codes[i] = next;
        next += 1;
        previous_width = lengths[i];
    }
    let mut out = Vec::new();
    for count in counts {
        out.extend_from_slice(&count.to_le_bytes());
    }
    out.extend_from_slice(&symbols);
    let (mut bits, mut used) = (0u32, 0usize);
    for &symbol in runs {
        let i = usize::from(symbol);
        bits = (bits << lengths[i]) | codes[i];
        used += lengths[i];
        while used >= 8 {
            used -= 8;
            out.push((bits >> used) as u8);
        }
    }
    if used > 0 {
        out.push((bits << (8 - used)) as u8);
    }
    Some(out)
}
