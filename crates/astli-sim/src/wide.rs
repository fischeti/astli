//! What the machine code calls for values of more than 64 bits: each is a
//! pointer to its words, the least significant first, with the bits above
//! its width 0.
//!
//! Every function is given memory that the code lays out, big enough for the
//! width it is given with it, and an output that no operand overlaps.

use std::slice::{from_raw_parts, from_raw_parts_mut};

use astli_ir::Binary;
use astli_sema::Bits;

/// How many words `width` bits take.
pub fn words(width: u32) -> usize {
    width.div_ceil(64) as usize
}

/// The mask of the low `count` bits of a word, `count` at most 64.
pub fn low(count: u32) -> u64 {
    match count {
        64.. => u64::MAX,
        count => (1 << count) - 1,
    }
}

/// The words of a value of `width` bits.
unsafe fn read<'a>(of: *const u64, width: u64) -> &'a [u64] {
    // SAFETY: as the module says of every pointer.
    unsafe { from_raw_parts(of, words(width as u32)) }
}

unsafe fn write<'a>(of: *mut u64, width: u64) -> &'a mut [u64] {
    // SAFETY: as the module says of every pointer.
    unsafe { from_raw_parts_mut(of, words(width as u32)) }
}

/// Clears the bits of `out` above `width`.
fn mask(out: &mut [u64], width: u64) {
    if let Some(last) = out.last_mut() {
        *last &= low((width as u32 - 1) % 64 + 1);
    }
}

/// The 64 bits of `of` from bit `at` up, 0 past its end.
fn chunk(of: &[u64], at: u64) -> u64 {
    let (index, shift) = ((at / 64) as usize, at % 64);
    let word = |index| of.get(index).copied().unwrap_or(0);
    match shift {
        0 => word(index),
        _ => word(index) >> shift | word(index + 1) << (64 - shift),
    }
}

/// Writes the low `count` bits of `bits`, 64 at most, over those of `out`
/// from bit `at` up, dropping what is past its end.
fn put(out: &mut [u64], at: u64, bits: u64, count: u32) {
    let (index, shift) = ((at / 64) as usize, at % 64);
    let mask = low(count);
    if let Some(word) = out.get_mut(index) {
        *word = *word & !(mask << shift) | (bits & mask) << shift;
    }
    if shift + u64::from(count) > 64
        && let Some(word) = out.get_mut(index + 1)
    {
        let shift = 64 - shift;
        *word = *word & !(mask >> shift) | (bits & mask) >> shift;
    }
}

/// Defines each function and [`HELPERS`], which says how the code calls it.
macro_rules! helpers {
    ($($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ident)? $body:block)*) => {
        $($(#[$doc])* pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // Some take no pointer.
            #[allow(unused_unsafe)]
            // SAFETY: as the module says of every pointer.
            unsafe { $body }
        })*

        /// Each function: its name, its address, how many operands it takes
        /// and whether it gives a word.
        pub const HELPERS: &[(&str, *const u8, usize, bool)] = &[$((
            stringify!($name),
            $name as *const u8,
            [$(stringify!($arg)),*].len(),
            [$(stringify!($ret), )? ""].len() == 2,
        )),*];
    };
}

helpers! {
    fn copy(out: *mut u64, of: *const u64, width: u64) {
        write(out, width).copy_from_slice(read(of, width));
    }

    /// Copies too, and says whether `out` was another before.
    fn update(out: *mut u64, of: *const u64, width: u64) -> u64 {
        let differs = read(out, width) != read(of, width);
        if differs {
            copy(out, of, width);
        }
        differs.into()
    }

    fn not(out: *mut u64, of: *const u64, width: u64) {
        let out = write(out, width);
        for (out, of) in out.iter_mut().zip(read(of, width)) {
            *out = !of;
        }
        mask(out, width);
    }

    fn parity(of: *const u64, width: u64) -> u64 {
        let ones: u32 = read(of, width).iter().map(|it| it.count_ones()).sum();
        u64::from(ones % 2)
    }

    /// `width` bits of `of`, which has `has`, from bit `at` up, 0 past its
    /// end.
    fn window(out: *mut u64, width: u64, of: *const u64, has: u64, at: u64) {
        let (out, of) = (write(out, width), read(of, has));
        let (index, shift) = ((at / 64) as usize, at % 64);
        let of = of.get(index..).unwrap_or_default();
        if shift != 0 && let Some(of) = of.get(..=out.len()) {
            // Two words of it to each of these, but for the ends.
            for (out, of) in out.iter_mut().zip(of.windows(2)) {
                *out = of[0] >> shift | of[1] << (64 - shift);
            }
        } else {
            for (index, out) in (0..).step_by(64).zip(&mut *out) {
                *out = chunk(of, shift + index);
            }
        }
        mask(out, width);
    }

    /// Replaces the bits of `out` from bit `at` up by those of `with`,
    /// dropping what is past its end.
    fn insert(out: *mut u64, width: u64, at: u64, with: *const u64, has: u64) {
        let out = write(out, width);
        for (index, &word) in (0..).step_by(64).zip(read(with, has)) {
            put(out, at + index, word, (has - index).min(64) as u32);
        }
        mask(out, width);
    }

    /// As [`insert`], of a value of `has` bits that is one word.
    fn insert_word(out: *mut u64, width: u64, at: u64, with: u64, has: u64) {
        let out = write(out, width);
        put(out, at, with, has as u32);
        mask(out, width);
    }

    fn and(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        each(out, a, b, width, |a, b| a & b);
    }

    fn or(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        each(out, a, b, width, |a, b| a | b);
    }

    fn xor(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        each(out, a, b, width, |a, b| a ^ b);
    }

    fn add(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        let mut carry = false;
        each(out, a, b, width, |a, b| {
            let (sum, first) = a.overflowing_add(b);
            let (sum, second) = sum.overflowing_add(carry.into());
            carry = first || second;
            sum
        });
    }

    fn sub(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        let mut borrow = false;
        each(out, a, b, width, |a, b| {
            let (rest, first) = a.overflowing_sub(b);
            let (rest, second) = rest.overflowing_sub(borrow.into());
            borrow = first || second;
            rest
        });
    }

    fn mul(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        let (out, a, b) = (write(out, width), read(a, width), read(b, width));
        out.fill(0);
        for (low, &a) in a.iter().enumerate().filter(|(_, a)| **a != 0) {
            let mut carry = 0;
            for (out, &b) in out[low..].iter_mut().zip(b) {
                let sum = u128::from(a) * u128::from(b) + u128::from(*out) + carry;
                *out = sum as u64;
                carry = sum >> 64;
            }
        }
        mask(out, width);
    }

    fn shl(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        let (out, a, by) = (write(out, width), read(a, width), amount(b, width));
        out.fill(0);
        if by < width {
            for (index, &word) in (0..).step_by(64).zip(a) {
                put(out, by + index, word, 64);
            }
        }
        mask(out, width);
    }

    fn shr(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        window(out, width, a, width, amount(b, width));
    }

    fn shr_signed(out: *mut u64, a: *const u64, b: *const u64, width: u64) {
        shr(out, a, b, width);
        if is_negative(read(a, width), width) {
            let out = write(out, width);
            let mut at = width - amount(b, width);
            while at < width {
                let count = 64 - at % 64;
                put(out, at, u64::MAX, count as u32);
                at += count;
            }
            mask(out, width);
        }
    }

    /// A division or a remainder, by the place of its operation in
    /// [`DIVISIONS`]; 0 by zero.
    fn divide(out: *mut u64, a: *const u64, b: *const u64, width: u64, op: u64) {
        let of = |it| Bits::from_words(width as u32, read(it, width));
        let out = write(out, width);
        match DIVISIONS[op as usize].of(&of(a), &of(b)) {
            Some(made) => out.copy_from_slice(made.words().expect("it is defined")),
            None => out.fill(0),
        }
    }

    fn equal(a: *const u64, b: *const u64, width: u64) -> u64 {
        (read(a, width) == read(b, width)).into()
    }

    fn less(a: *const u64, b: *const u64, width: u64) -> u64 {
        read(a, width).iter().rev().lt(read(b, width).iter().rev()).into()
    }

    fn less_signed(a: *const u64, b: *const u64, width: u64) -> u64 {
        let negative = |it| is_negative(read(it, width), width);
        match (negative(a), negative(b)) {
            (true, false) => 1,
            (false, true) => 0,
            _ => less(a, b, width),
        }
    }

    /// Of one word, 0 by zero, where the machine's own traps on that and on an
    /// overflow.
    fn div_word(a: i64, b: i64) -> i64 {
        a.checked_div(b).unwrap_or(if b == 0 { 0 } else { a })
    }

    fn rem_word(a: i64, b: i64) -> i64 {
        a.checked_rem(b).unwrap_or(0)
    }
}

pub const DIVISIONS: [Binary; 4] = [Binary::DivU, Binary::DivS, Binary::RemU, Binary::RemS];

/// Gives `out` what `f` makes of each two words, from the lowest up.
unsafe fn each(
    out: *mut u64,
    a: *const u64,
    b: *const u64,
    width: u64,
    mut f: impl FnMut(u64, u64) -> u64,
) {
    // SAFETY: as the module says of every pointer.
    let (out, a, b) = unsafe { (write(out, width), read(a, width), read(b, width)) };
    for (out, (&a, &b)) in out.iter_mut().zip(a.iter().zip(b)) {
        *out = f(a, b);
    }
    mask(out, width);
}

/// How far a shift goes, `width` at most.
unsafe fn amount(by: *const u64, width: u64) -> u64 {
    // SAFETY: as the module says of every pointer.
    let by = unsafe { read(by, width) };
    match by[1..].iter().all(|&word| word == 0) {
        true => by[0].min(width),
        false => width,
    }
}

fn is_negative(of: &[u64], width: u64) -> bool {
    chunk(of, width - 1) == 1
}
