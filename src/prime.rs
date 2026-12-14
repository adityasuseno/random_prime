use std::fs::File;
use std::io::{self, Read};

use crate::bigint::{BigUint, MontgomeryCtx};

const SMALL_PRIMES: &[u64] = &[
    3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
    101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193,
    197, 199, 211, 223, 227, 229, 233, 239, 241, 251, 257, 263, 269, 271, 277, 281, 283, 293, 307,
    311, 313, 317, 331, 337, 347, 349, 353, 359, 367, 373, 379, 383, 389, 397, 401, 409, 419, 421,
    431, 433, 439, 443, 449, 457, 461, 463, 467, 479, 487, 491, 499, 503, 509, 521, 523, 541, 547,
    557, 563, 569, 571, 577, 587, 593, 599, 601, 607, 613, 617, 619, 631, 641, 643, 647, 653, 659,
    661, 673, 677, 683, 691, 701, 709, 719, 727, 733, 739, 743, 751, 757, 761, 769, 773, 787, 797,
    809, 811, 821, 823, 827, 829, 839, 853, 857, 859, 863, 877, 881, 883, 887, 907, 911, 919, 929,
    937, 941, 947, 953, 967, 971, 977, 983, 991, 997,
];

/// Deterministic Miller-Rabin bases for all 64-bit unsigned integers.
const DET_BASES_64: &[u64] = &[2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
const EXTRA_RANDOM_ROUNDS: usize = 28;

/// Buffered OS random byte generator backed by `/dev/urandom`.
pub struct Csprng {
    file: File,
    buf: [u8; 4096],
    pos: usize,
    len: usize,
}

impl Csprng {
    pub fn new() -> io::Result<Self> {
        let file = File::open("/dev/urandom")?;
        Ok(Self {
            file,
            buf: [0u8; 4096],
            pos: 0,
            len: 0,
        })
    }

    fn fill_bytes(&mut self, mut out: &mut [u8]) -> io::Result<()> {
        while !out.is_empty() {
            if self.pos >= self.len {
                let n = self.file.read(&mut self.buf)?;
                if n == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "unexpected EOF reading /dev/urandom",
                    ));
                }
                self.pos = 0;
                self.len = n;
            }
            let avail = self.len - self.pos;
            let take = avail.min(out.len());
            out[..take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            out = &mut out[take..];
        }
        Ok(())
    }

    fn next_u8(&mut self) -> io::Result<u8> {
        let mut b = [0u8; 1];
        self.fill_bytes(&mut b)?;
        Ok(b[0])
    }

    fn next_u64(&mut self) -> io::Result<u64> {
        let mut bytes = [0u8; 8];
        self.fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    /// Returns a uniformly distributed value in `0..limit` without modulo bias.
    pub fn next_range_u8(&mut self, limit: u8) -> io::Result<u8> {
        debug_assert!(limit > 0);
        let max_valid = (256u16 / limit as u16) * limit as u16;
        loop {
            let b = self.next_u8()? as u16;
            if b < max_valid {
                return Ok((b % limit as u16) as u8);
            }
        }
    }

    /// Returns a uniformly distributed `BigUint` in `[0, bound)`.
    fn next_biguint_below(&mut self, bound: &BigUint) -> io::Result<BigUint> {
        debug_assert!(!bound.is_zero());
        let bits = bound.bit_len();
        let limb_count = bound.limbs.len();
        let rem_bits = bits % 64;
        let top_mask = if rem_bits == 0 {
            u64::MAX
        } else {
            (1u64 << rem_bits) - 1
        };

        loop {
            let mut limbs = Vec::with_capacity(limb_count);
            for _ in 0..limb_count {
                limbs.push(self.next_u64()?);
            }
            if let Some(last) = limbs.last_mut() {
                *last &= top_mask;
            }
            while limbs.last() == Some(&0) {
                limbs.pop();
            }
            let candidate = BigUint { limbs };
            if &candidate < bound {
                return Ok(candidate);
            }
        }
    }
}

fn passes_miller_rabin_witness(
    ctx: &MontgomeryCtx<'_>,
    d: &BigUint,
    s: usize,
    a: &BigUint,
) -> bool {
    let a_mont = ctx.to_mont(a);
    let mut x = ctx.pow(&a_mont, d);
    if x == ctx.one_mont || x == ctx.minus_one_mont {
        return true;
    }
    for _ in 1..s {
        x = ctx.mul(&x, &x);
        if x == ctx.minus_one_mont {
            return true;
        }
        if x == ctx.one_mont {
            return false;
        }
    }
    false
}

/// Checks whether `n` is prime (deterministic for `n <= u64::MAX`, 40-round Miller-Rabin above).
pub fn is_probable_prime(n: &BigUint, rng: &mut Csprng) -> io::Result<bool> {
    if let Some(val) = n.to_u64() {
        if val < 2 {
            return Ok(false);
        }
        if val == 2 || val == 3 {
            return Ok(true);
        }
    }
    if n.is_even() {
        return Ok(false);
    }

    for &p in SMALL_PRIMES {
        if n.to_u64() == Some(p) {
            return Ok(true);
        }
        if n.rem_u64(p) == 0 {
            return Ok(false);
        }
    }

    let n_minus_1 = n.sub_u64(1);
    let s = n_minus_1.trailing_zeros();
    let d = n_minus_1.shr(s);
    let ctx = MontgomeryCtx::new(n);

    for &base in DET_BASES_64 {
        if let Some(val) = n.to_u64()
            && base >= val
        {
            break;
        }
        let a = BigUint::from_u64(base);
        if !passes_miller_rabin_witness(&ctx, &d, s, &a) {
            return Ok(false);
        }
    }

    if n.to_u64().is_some() {
        return Ok(true);
    }

    let span = n.sub_u64(3);
    for _ in 0..EXTRA_RANDOM_ROUNDS {
        let offset = rng.next_biguint_below(&span)?;
        let a = add_u64_to(&offset, 2);
        if !passes_miller_rabin_witness(&ctx, &d, s, &a) {
            return Ok(false);
        }
    }

    Ok(true)
}

fn add_u64_to(n: &BigUint, v: u64) -> BigUint {
    let mut out = n.clone();
    out.mul_add_u64(1, v);
    out
}

/// Generates a random prime number with exactly `digits` decimal digits.
pub fn generate_random_prime(digits: usize, rng: &mut Csprng) -> io::Result<String> {
    if digits == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "digit count must be at least 1",
        ));
    }

    if digits == 1 {
        const ONE_DIGIT_PRIMES: [&str; 4] = ["2", "3", "5", "7"];
        let idx = rng.next_range_u8(4)? as usize;
        return Ok(ONE_DIGIT_PRIMES[idx].to_string());
    }

    const LAST_DIGITS: [u8; 4] = [1, 3, 7, 9];
    let mut buf = vec![0u8; digits];

    loop {
        buf[0] = 1 + rng.next_range_u8(9)?;
        for d in &mut buf[1..digits - 1] {
            *d = rng.next_range_u8(10)?;
        }
        buf[digits - 1] = LAST_DIGITS[rng.next_range_u8(4)? as usize];

        let candidate = BigUint::from_decimal_digits(&buf);
        if is_probable_prime(&candidate, rng)? {
            let s: String = buf.into_iter().map(|d| (b'0' + d) as char).collect();
            return Ok(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_prime_trial(n: u64) -> bool {
        if n < 2 {
            return false;
        }
        if n == 2 {
            return true;
        }
        if n.is_multiple_of(2) {
            return false;
        }
        let mut d = 3u64;
        while d * d <= n {
            if n.is_multiple_of(d) {
                return false;
            }
            d += 2;
        }
        true
    }

    #[test]
    fn primality_matches_trial_division_up_to_20000() {
        let mut rng = Csprng::new().unwrap();
        for n in 0..=20_000u64 {
            let expected = is_prime_trial(n);
            let got = is_probable_prime(&BigUint::from_u64(n), &mut rng).unwrap();
            assert_eq!(got, expected, "mismatch for {n}");
        }
    }

    #[test]
    fn carmichael_and_pseudoprimes_rejected() {
        let mut rng = Csprng::new().unwrap();
        for &c in &[561u64, 1105, 1729, 2465, 2821, 6601, 8911, 341550071728321] {
            assert!(
                !is_probable_prime(&BigUint::from_u64(c), &mut rng).unwrap(),
                "false positive for {c}"
            );
        }
    }

    #[test]
    fn generated_primes_have_exact_digits_and_are_prime() {
        let mut rng = Csprng::new().unwrap();
        for digits in [1, 2, 3, 5, 10, 25, 60] {
            let p_str = generate_random_prime(digits, &mut rng).unwrap();
            assert_eq!(p_str.len(), digits);
            assert!(!p_str.starts_with('0'));

            let digit_bytes: Vec<u8> = p_str.bytes().map(|b| b - b'0').collect();
            let p = BigUint::from_decimal_digits(&digit_bytes);
            assert!(is_probable_prime(&p, &mut rng).unwrap());
            if digits <= 9 {
                let val: u64 = p_str.parse().unwrap();
                assert!(is_prime_trial(val), "{val} is not prime");
            }
        }
    }

    #[test]
    fn zero_digits_returns_error() {
        let mut rng = Csprng::new().unwrap();
        assert!(generate_random_prime(0, &mut rng).is_err());
    }
}
