# Optional C4FM speech components

The optional `c4fm-speech` build uses the C components listed here in addition to
the Rust dependencies in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
Keep these notices with firmware downloads that include this feature. The
generated Rust dependency notice file is maintained separately.

## Speech codec

`umvoice` includes a modified subset of the original ISC-licensed
[szechyjs/mbelib](https://github.com/szechyjs/mbelib) at commit
`9a04ed5c78176a9965f3d43f7aa1b1f5330e771f`.

- [Original copyright and ISC permission](../overlay/digimodes/umvoice/vendor/mbelib/COPYRIGHT)
- [Source inventory](../overlay/digimodes/umvoice/vendor/mbelib/UPSTREAM.json)
- [Changes to that source](../overlay/digimodes/umvoice/vendor/mbelib/PATCHES.md)
- [Original README, including its patent notice](../overlay/digimodes/umvoice/vendor/mbelib/README.upstream.md)
- [Rust wrapper and build code license](../overlay/digimodes/umvoice/LICENSE)

## Newlib maths and runtime

The ARM build uses `libm.a` and `libc_nano.a` from newlib 3.3.0, package revision
`3.3.0-1.3`, for the `thumb/v7e-m+fp/hard` multilib. These archives are external
build inputs; their source is not copied into the firmware overlay.

The following texts are retained without edits:

- [Newlib 3.3.0 COPYING.NEWLIB](c4fm-native/newlib-3.3.0-COPYING.NEWLIB.txt),
  from the [newlib-3.3.0 source tag](https://github.com/mirror/newlib-cygwin/blob/newlib-3.3.0/COPYING.NEWLIB).
- [The copyright file supplied with the binary package](c4fm-native/newlib-3.3.0-1.3-package-copyright.txt).
- [File-specific ARM memory-helper notices](c4fm-native/newlib-3.3.0-arm-source-notices.txt),
  with the exact source comment blocks and source file hashes. These notices
  are additional to the two collection files above.

Newlib's notice collection covers many platforms and optional components. A
notice in that collection does not mean that its corresponding code appears in
this firmware. Newlib's file-specific notices and its stated defaults identify
the terms for individual source files. The [upstream release directory](https://sourceware.org/pub/newlib/)
provides the original source release.

The experimental native firmware link selected these members. Cargo bundles
the selected `libm` objects into the `umvoice` Rust archive, so the map names that
archive for those objects:

| Archive | Members, without the `lib_a-` prefix and `.o` suffix |
| --- | --- |
| `libm.a`, bundled in `umvoice` | `sf_cos`, `sf_sin`, `wf_exp`, `wf_fmod`, `wf_log`, `wf_pow`, `ef_exp`, `ef_fmod`, `ef_log`, `ef_pow`, `ef_rem_pio2`, `ef_sqrt`, `kf_cos`, `kf_rem_pio2`, `kf_sin`, `s_lib_ver`, `sf_fabs`, `sf_floor`, `sf_rint` |
| `libc_nano.a` | `aeabi_memclr`, `aeabi_memcpy`, `aeabi_memmove-soft`, `aeabi_memset-soft`, `errno`, `impure`, `memcmp`, `memcpy`, `memset`, `sf_finite`, `sf_nan`, `sf_scalbn` |

The inspected maths source files retain the Sun Microsystems permission notice
and, where present, the float conversion credit to Ian Lance Taylor, Cygnus
Support. `sf_nan.c` credits Cygnus Support and has no separate permission block.
The inspected `errno.c`, `impure.c`, generic `memcmp.c` and `memset.c` also have no separate
permission block. The defaults at the start of `COPYING.NEWLIB` apply where a
source file does not state otherwise. The complete notice collection above
preserves those default notices and the Sun notice.

The selected ARM ABI and memory-copy helpers have file-specific ARM copyright
and permission blocks. The additional ARM notice file retains the relevant
2013, 2014, 2015 and 2013-2015 notices, including the Thumb-2 implementations and
the conditional `memcpy` source variants. This preserves the notices for either
the speed or size configuration of that helper.

The complete firmware's link map remains the record of which members are
actually included. A different compiler, newlib version or build profile can
change that selection. Check the map and retain the matching source notices
when updating these build inputs.

## Toolchain and artifact identity

The C code was compiled with GNU Arm Embedded GCC 10.3.1, package
`15:10.3-2021.07-4`. Neither the standalone codec verification map nor the inspected
native firmware map selected a `libgcc.a` member. The optional firmware build
explicitly requests `libm` and `libc_nano`.
If a future build includes GCC runtime helpers, inspect the notices on those
source files and the [GCC Runtime Library Exception](https://www.gnu.org/licenses/gcc-exception-3.1.html).

SHA-256 values for the retained notices and inspected build inputs:

| File | SHA-256 |
| --- | --- |
| `newlib-3.3.0-COPYING.NEWLIB.txt` | `dec5d419a7a4b27c064c8367a21e5d7b58aefc162719dc169bc4f82a88994859` |
| `newlib-3.3.0-1.3-package-copyright.txt` | `0383bc85177c121b1ee5e00ff07f51d0cab2dd5bbe51875fdff01a91c234c3ae` |
| `newlib-3.3.0-arm-source-notices.txt` | `f72f1a847ee9ea93b024fef80f226a0a86561e639ce979690699df96ffc1503c` |
| `libnewlib-arm-none-eabi_3.3.0-1.3_all.deb` | `20a3900b6513496f476e959fe313ee339049fea0f298ac4d5daa0ea5c642fa58` |
| `libnewlib-dev_3.3.0-1.3_all.deb` | `73d10595a2f26c6d663a855b5ee0e9717688313536c0083883576deba0763bf3` |
| `thumb/v7e-m+fp/hard/libm.a` | `9a71551bce5a1a18e18372c862c325b7ca6796cc5fa7bf639fd383ace57ebacd` |
| `thumb/v7e-m+fp/hard/libc_nano.a` | `21de86c3102792584465a772e56c88ed99299a49605ea7b3c25a309419bd72a4` |
