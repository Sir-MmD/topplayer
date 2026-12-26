//! Color mixing for red/cyan style glasses.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnaglyphColors {
    RedCyan,
    GreenMagenta,
    YellowBlue,
    RedBlue,
    RedGreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnaglyphStyle {
    Gray,
    HalfColor,
    Color,
    /// Least-squares mix by Eric Dubois: the least ghosting.
    Dubois,
}

type Rows = [[f32; 3]; 3];
const LUMA: [f32; 3] = [0.299, 0.587, 0.114];

/// Row-major color matrices for the left and right eye; the two results are added.
/// Red/blue and red/green glasses only carry gray, and Dubois mixes exist for the other three.
pub fn matrices(colors: AnaglyphColors, style: AnaglyphStyle) -> (Rows, Rows) {
    use AnaglyphColors::*;
    use AnaglyphStyle::*;
    if style == Dubois {
        match colors {
            RedCyan => return (
                [[0.4561, 0.500484, 0.176381], [-0.0400822, -0.0378246, -0.0157589], [-0.0152161, -0.0205971, -0.00546856]],
                [[-0.0434706, -0.0879388, -0.00155529], [0.378476, 0.73364, -0.0184503], [-0.0721527, -0.112961, 1.2264]],
            ),
            GreenMagenta => return (
                [[-0.062, -0.158, -0.039], [0.284, 0.668, 0.143], [-0.015, -0.027, 0.021]],
                [[0.529, 0.705, 0.024], [-0.016, -0.015, -0.065], [0.009, 0.075, 0.937]],
            ),
            YellowBlue => return (
                [[1.062, -0.205, 0.299], [-0.026, 0.908, 0.068], [-0.038, -0.173, 0.022]],
                [[-0.016, -0.123, -0.017], [0.006, 0.062, -0.017], [0.094, 0.185, 0.911]],
            ),
            RedBlue | RedGreen => {}
        }
    }
    // Which output channels each eye drives.
    let (left, right) = match colors {
        RedCyan => ([true, false, false], [false, true, true]),
        GreenMagenta => ([false, true, false], [true, false, true]),
        YellowBlue => ([true, true, false], [false, false, true]),
        RedBlue => ([true, false, false], [false, false, true]),
        RedGreen => ([true, false, false], [false, true, false]),
    };
    let gray_only = matches!(colors, RedBlue | RedGreen);
    let mix = |on: [bool; 3], gray: bool| -> Rows {
        std::array::from_fn(|row| match (on[row], gray) {
            (false, _) => [0.0; 3],
            (true, true) => LUMA,
            (true, false) => std::array::from_fn(|col| f32::from(row == col)),
        })
    };
    // Half color grays the eye behind the single-color filter, which cuts flicker between eyes.
    let single = |on: [bool; 3]| on.iter().filter(|c| **c).count() == 1;
    let gray = |on| gray_only || style == Gray || (style == HalfColor && single(on));
    (mix(left, gray(left)), mix(right, gray(right)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_stays_neutral() {
        use AnaglyphColors::*;
        use AnaglyphStyle::*;
        for colors in [RedCyan, GreenMagenta, YellowBlue] {
            for style in [Gray, HalfColor, Color, Dubois] {
                let (l, r) = matrices(colors, style);
                for row in 0..3 {
                    let sum: f32 = l[row].iter().chain(&r[row]).sum();
                    assert!((sum - 1.0).abs() < 0.08, "{colors:?} {style:?} row {row}: {sum}");
                }
            }
        }
    }
}
