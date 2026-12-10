//! Reed-Solomon error-correction over GF(256) with primitive polynomial `x^8 + x^4 + x^3 + x^2 + 1`.

const GF_POLY: u16 = 0x011D;

/// Multiplies two elements in GF(256) modulo `0x11D`.
#[must_use]
pub(crate) fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut acc = 0_u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            acc ^= a;
        }
        let carry = (a & 0x80) != 0;
        a <<= 1;
        if carry {
            a ^= (GF_POLY & 0xFF) as u8;
        }
        b >>= 1;
    }
    acc
}

/// Computes the monic generator polynomial of degree `degree`, returning coefficients from highest
/// non-leading term (`x^{degree-1}`) down to the constant term (`x^0`).
#[must_use]
pub(crate) fn generator_poly(degree: usize) -> Vec<u8> {
    let mut coeffs = vec![0_u8; degree];
    coeffs[degree - 1] = 1;
    let mut root = 1_u8;
    for _ in 0..degree {
        for j in 0..degree {
            coeffs[j] = gf_mul(coeffs[j], root);
            if j + 1 < degree {
                coeffs[j] ^= coeffs[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    coeffs
}

/// Computes the `ec_count` Reed-Solomon remainder bytes for `data`.
#[must_use]
pub(crate) fn remainder(data: &[u8], ec_count: usize) -> Vec<u8> {
    let poly = generator_poly(ec_count);
    let mut rem = vec![0_u8; ec_count];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.rotate_left(1);
        rem[ec_count - 1] = 0;
        for (slot, &coeff) in rem.iter_mut().zip(&poly) {
            *slot ^= gf_mul(coeff, factor);
        }
    }
    rem
}
