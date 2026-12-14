use std::cmp::Ordering;
use std::fmt;

/// Arbitrary-precision unsigned integer stored in little-endian 64-bit limbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigUint {
    pub(crate) limbs: Vec<u64>,
}

impl BigUint {
    pub fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    pub fn one() -> Self {
        Self { limbs: vec![1] }
    }

    pub fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self::zero()
        } else {
            Self { limbs: vec![v] }
        }
    }

    /// Parses a slice of decimal digits (`0..=9`, most-significant digit first).
    pub fn from_decimal_digits(digits: &[u8]) -> Self {
        let mut acc = Self::zero();
        for chunk in digits.chunks(19) {
            let mut val = 0u64;
            let mut pow10 = 1u64;
            for &d in chunk {
                debug_assert!(d <= 9);
                val = val * 10 + d as u64;
                pow10 *= 10;
            }
            acc.mul_add_u64(pow10, val);
        }
        acc
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    pub fn is_even(&self) -> bool {
        self.limbs.first().is_none_or(|&l| l & 1 == 0)
    }

    pub fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 64 + (64 - top.leading_zeros() as usize),
        }
    }

    pub fn trailing_zeros(&self) -> usize {
        for (i, &limb) in self.limbs.iter().enumerate() {
            if limb != 0 {
                return i * 64 + limb.trailing_zeros() as usize;
            }
        }
        0
    }

    pub fn get_bit(&self, bit_idx: usize) -> bool {
        let limb_idx = bit_idx / 64;
        if limb_idx >= self.limbs.len() {
            return false;
        }
        (self.limbs[limb_idx] >> (bit_idx % 64)) & 1 == 1
    }

    pub fn shr(&self, bits: usize) -> Self {
        let word_shift = bits / 64;
        if word_shift >= self.limbs.len() {
            return Self::zero();
        }
        let bit_shift = bits % 64;
        if bit_shift == 0 {
            let mut out = Self {
                limbs: self.limbs[word_shift..].to_vec(),
            };
            out.normalize();
            return out;
        }
        let len = self.limbs.len() - word_shift;
        let mut limbs = Vec::with_capacity(len);
        for i in 0..len {
            let lo = self.limbs[i + word_shift] >> bit_shift;
            let hi = if i + word_shift + 1 < self.limbs.len() {
                self.limbs[i + word_shift + 1] << (64 - bit_shift)
            } else {
                0
            };
            limbs.push(lo | hi);
        }
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    pub fn mul_add_u64(&mut self, mul: u64, add: u64) {
        if mul == 0 {
            *self = Self::from_u64(add);
            return;
        }
        let mut carry = add as u128;
        for limb in &mut self.limbs {
            let prod = (*limb as u128) * (mul as u128) + carry;
            *limb = prod as u64;
            carry = prod >> 64;
        }
        if carry > 0 {
            self.limbs.push(carry as u64);
        }
        self.normalize();
    }

    pub fn sub_u64(&self, v: u64) -> Self {
        if v == 0 {
            return self.clone();
        }
        let mut limbs = self.limbs.clone();
        let mut borrow = v as u128;
        for limb in &mut limbs {
            let cur = *limb as u128;
            if cur >= borrow {
                *limb = (cur - borrow) as u64;
                borrow = 0;
                break;
            } else {
                *limb = ((1u128 << 64) + cur - borrow) as u64;
                borrow = 1;
            }
        }
        debug_assert_eq!(borrow, 0, "BigUint::sub_u64 underflow");
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    pub fn rem_u64(&self, d: u64) -> u64 {
        debug_assert!(d != 0);
        let d128 = d as u128;
        let mut rem = 0u128;
        for &limb in self.limbs.iter().rev() {
            rem = ((rem << 64) | (limb as u128)) % d128;
        }
        rem as u64
    }

    pub fn div_rem_u64(&self, d: u64) -> (Self, u64) {
        debug_assert!(d != 0);
        let d128 = d as u128;
        let mut q = vec![0u64; self.limbs.len()];
        let mut rem = 0u128;
        for (i, &limb) in self.limbs.iter().enumerate().rev() {
            let cur = (rem << 64) | (limb as u128);
            q[i] = (cur / d128) as u64;
            rem = cur % d128;
        }
        let mut quotient = Self { limbs: q };
        quotient.normalize();
        (quotient, rem as u64)
    }

    pub fn to_u64(&self) -> Option<u64> {
        match self.limbs.len() {
            0 => Some(0),
            1 => Some(self.limbs[0]),
            _ => None,
        }
    }
}

impl Ord for BigUint {
    fn cmp(&self, other: &Self) -> Ordering {
        self.limbs.len().cmp(&other.limbs.len()).then_with(|| {
            for (a, b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
                match a.cmp(b) {
                    Ordering::Equal => continue,
                    non_eq => return non_eq,
                }
            }
            Ordering::Equal
        })
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for BigUint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_zero() {
            return f.write_str("0");
        }
        const BASE: u64 = 10_000_000_000_000_000_000;
        let mut cur = self.clone();
        let mut chunks = Vec::new();
        while !cur.is_zero() {
            let (q, r) = cur.div_rem_u64(BASE);
            chunks.push(r);
            cur = q;
        }
        let top = chunks.pop().unwrap();
        write!(f, "{top}")?;
        for chunk in chunks.into_iter().rev() {
            write!(f, "{chunk:019}")?;
        }
        Ok(())
    }
}

/// Precomputed Montgomery arithmetic context for an odd modulus `n > 1`.
pub struct MontgomeryCtx<'a> {
    n: &'a [u64],
    k: usize,
    n0_inv: u64,
    pub(crate) one_mont: Vec<u64>,
    pub(crate) minus_one_mont: Vec<u64>,
    r2_mont: Vec<u64>,
}

impl<'a> MontgomeryCtx<'a> {
    pub fn new(modulus: &'a BigUint) -> Self {
        debug_assert!(!modulus.is_even() && modulus > &BigUint::one());
        let n = &modulus.limbs;
        let k = n.len();

        // Compute -n[0]^{-1} mod 2^64 via Hensel lifting.
        let n0 = n[0];
        let mut inv = 1u64;
        for _ in 0..6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(n0.wrapping_mul(inv)));
        }
        let n0_inv = inv.wrapping_neg();

        // Compute R mod n = 2^(64*k) mod n and 2*R mod n by starting at 2^(bits-1) < n.
        let bits = modulus.bit_len();
        let mut r = vec![0u64; k];
        r[(bits - 1) / 64] = 1u64 << ((bits - 1) % 64);

        let steps = 64 * k - (bits - 1);
        for _ in 0..steps {
            shl1_mod_in_place(&mut r, n);
        }
        let one_mont = r.clone();

        let mut two_mont = r;
        shl1_mod_in_place(&mut two_mont, n);

        // (2*R)^2 * R^{-1} = 4*R, so raising 2*R to the power 64*k in Montgomery form yields R^2 mod n.
        let r2_mont = pow_usize_raw(&two_mont, 64 * k, n, n0_inv, &one_mont);

        // -1 in Montgomery form is (n - 1) * R mod n = n - (R mod n).
        let mut minus_one_mont = vec![0u64; k];
        sub_slices(n, &one_mont, &mut minus_one_mont);

        Self {
            n,
            k,
            n0_inv,
            one_mont,
            minus_one_mont,
            r2_mont,
        }
    }

    /// Converts `a` (with `a < n`) into Montgomery representation `a * R mod n`.
    pub fn to_mont(&self, a: &BigUint) -> Vec<u64> {
        let mut padded = vec![0u64; self.k];
        let copy_len = a.limbs.len().min(self.k);
        padded[..copy_len].copy_from_slice(&a.limbs[..copy_len]);
        mont_mul_raw(&padded, &self.r2_mont, self.n, self.n0_inv)
    }

    /// Computes `(a_mont * b_mont) * R^{-1} mod n`.
    pub fn mul(&self, a_mont: &[u64], b_mont: &[u64]) -> Vec<u64> {
        mont_mul_raw(a_mont, b_mont, self.n, self.n0_inv)
    }

    /// Computes `(base_mont)^exp` in Montgomery domain.
    pub fn pow(&self, base_mont: &[u64], exp: &BigUint) -> Vec<u64> {
        let mut res = self.one_mont.clone();
        let bit_len = exp.bit_len();
        for bit_idx in (0..bit_len).rev() {
            res = self.mul(&res, &res);
            if exp.get_bit(bit_idx) {
                res = self.mul(&res, base_mont);
            }
        }
        res
    }
}

fn cmp_slices(a: &[u64], b: &[u64]) -> Ordering {
    for (&x, &y) in a.iter().rev().zip(b.iter().rev()) {
        match x.cmp(&y) {
            Ordering::Equal => continue,
            non_eq => return non_eq,
        }
    }
    Ordering::Equal
}

fn sub_slices(a: &[u64], b: &[u64], out: &mut [u64]) {
    let mut borrow = 0u128;
    for i in 0..a.len() {
        let ai = a[i] as u128;
        let bi = b[i] as u128 + borrow;
        if ai >= bi {
            out[i] = (ai - bi) as u64;
            borrow = 0;
        } else {
            out[i] = ((1u128 << 64) + ai - bi) as u64;
            borrow = 1;
        }
    }
    debug_assert_eq!(borrow, 0);
}

fn shl1_mod_in_place(a: &mut [u64], n: &[u64]) {
    let mut carry = 0u64;
    for limb in a.iter_mut() {
        let next_carry = *limb >> 63;
        *limb = (*limb << 1) | carry;
        carry = next_carry;
    }
    if carry != 0 || cmp_slices(a, n) != Ordering::Less {
        let mut borrow = 0u128;
        for i in 0..a.len() {
            let ai = a[i] as u128;
            let ni = n[i] as u128 + borrow;
            if ai >= ni {
                a[i] = (ai - ni) as u64;
                borrow = 0;
            } else {
                a[i] = ((1u128 << 64) + ai - ni) as u64;
                borrow = 1;
            }
        }
    }
}

fn mont_mul_raw(a: &[u64], b: &[u64], n: &[u64], n0_inv: u64) -> Vec<u64> {
    let k = n.len();
    let mut t = vec![0u64; 2 * k + 1];

    // Step 1: t = a * b
    for i in 0..k {
        let ai = a[i] as u128;
        let mut carry = 0u128;
        for j in 0..k {
            let prod = ai * (b[j] as u128) + (t[i + j] as u128) + carry;
            t[i + j] = prod as u64;
            carry = prod >> 64;
        }
        t[i + k] = carry as u64;
    }

    // Step 2: Montgomery reduction
    for i in 0..k {
        let m = t[i].wrapping_mul(n0_inv) as u128;
        let mut carry = 0u128;
        for j in 0..k {
            let prod = m * (n[j] as u128) + (t[i + j] as u128) + carry;
            t[i + j] = prod as u64;
            carry = prod >> 64;
        }
        let mut idx = i + k;
        while carry > 0 {
            let sum = (t[idx] as u128) + carry;
            t[idx] = sum as u64;
            carry = sum >> 64;
            idx += 1;
        }
    }

    // Result is in t[k..2*k+1], strictly less than 2*n.
    let mut out = t[k..2 * k].to_vec();
    if t[2 * k] != 0 || cmp_slices(&out, n) != Ordering::Less {
        let mut borrow = 0u128;
        for i in 0..k {
            let oi = out[i] as u128;
            let ni = n[i] as u128 + borrow;
            if oi >= ni {
                out[i] = (oi - ni) as u64;
                borrow = 0;
            } else {
                out[i] = ((1u128 << 64) + oi - ni) as u64;
                borrow = 1;
            }
        }
    }
    out
}

fn pow_usize_raw(
    base_mont: &[u64],
    exp: usize,
    n: &[u64],
    n0_inv: u64,
    one_mont: &[u64],
) -> Vec<u64> {
    let mut res = one_mont.to_vec();
    let mut base = base_mont.to_vec();
    let mut e = exp;
    while e > 0 {
        if e & 1 == 1 {
            res = mont_mul_raw(&res, &base, n, n0_inv);
        }
        e >>= 1;
        if e > 0 {
            base = mont_mul_raw(&base, &base, n, n0_inv);
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_roundtrip_large() {
        let s = "12345678901234567890123456789012345678901234567890987654321";
        let digits: Vec<u8> = s.bytes().map(|b| b - b'0').collect();
        let n = BigUint::from_decimal_digits(&digits);
        assert_eq!(n.to_string(), s);
    }

    #[test]
    fn montgomery_mod_pow_matches_known_values() {
        // 3^200 mod 97 = 3^(200 % 96) = 3^8 = 6561 = 67*97 + 62 => 62
        let n = BigUint::from_u64(97);
        let ctx = MontgomeryCtx::new(&n);
        let a_mont = ctx.to_mont(&BigUint::from_u64(3));
        let pow_mont = ctx.pow(&a_mont, &BigUint::from_u64(200));
        let mut one = vec![0u64; ctx.k];
        one[0] = 1;
        let res = ctx.mul(&pow_mont, &one);
        assert_eq!(res[0], 62);
    }

    #[test]
    fn montgomery_multi_limb_fermat_check() {
        // 2^127 - 1 is a Mersenne prime (170141183460469231731687303715884105727)
        let s = "170141183460469231731687303715884105727";
        let digits: Vec<u8> = s.bytes().map(|b| b - b'0').collect();
        let p = BigUint::from_decimal_digits(&digits);
        let ctx = MontgomeryCtx::new(&p);
        let base = ctx.to_mont(&BigUint::from_u64(5));
        let res = ctx.pow(&base, &p.sub_u64(1));
        assert_eq!(res, ctx.one_mont);
    }
}
