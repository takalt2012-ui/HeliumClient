//! Helium's mark as the game draws it before a Helium player's name in the player list: a small
//! "H" in Helium violet (#6b4bff, the launcher's default accent), 8×8 with a margin below.

/// The mark's rectangles in its 8×8 square: `(x, y, width, height, ARGB)`.
pub const MARK: [(u8, u8, u8, u8, u32); 3] = [
    (1, 0, 2, 7, 0xFF6B_4BFF),
    (5, 0, 2, 7, 0xFF6B_4BFF),
    (3, 3, 2, 1, 0xFF6B_4BFF),
];

/// The mark as 8×8 RGBA texels, rows from the top.
pub fn texels() -> [[u8; 4]; 64] {
    let mut out = [[0; 4]; 64];
    for (x, y, w, h, argb) in MARK {
        let [a, r, g, b] = argb.to_be_bytes();
        for yy in y..y + h {
            for xx in x..x + w {
                out[usize::from(yy) * 8 + usize::from(xx)] = [r, g, b, a];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_fits_its_square_and_paints_something() {
        for (x, y, w, h, _) in MARK {
            assert!(w > 0 && h > 0 && x + w <= 8 && y + h <= 8);
        }
        let painted = texels().iter().filter(|t| t[3] != 0).count();
        assert!(
            (20..=40).contains(&painted),
            "an unobtrusive mark, not a block: {painted}"
        );
    }
}
