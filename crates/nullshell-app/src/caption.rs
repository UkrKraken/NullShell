//! Decide which title areas can be separated from the application. Coordinates
//! here are physical offsets from GetWindowRect, including the invisible border.
#[derive(Debug, PartialEq, Eq)]
pub enum Treatment {
    Standard,
    Clip(i32),
    Preserve,
}

#[derive(Debug, Default)]
pub struct Measurements {
    pub explorer: bool,
    pub ribbon: bool,
    pub client_top: i32,
    pub caption_bottom: i32,
    pub buttons_bottom: i32,
    pub expected: i32,
    pub height: i32,
}

impl Measurements {
    pub fn treatment(&self) -> Treatment {
        let expected = self.expected;
        if !(12..=512).contains(&expected) {
            return Treatment::Preserve;
        }
        // Reject full-client frames, unusually tall toolbars and tiny windows.
        let credible =
            |n: i32| (expected * 3 / 4..=expected * 5 / 4).contains(&n) && self.height > n * 2;
        if self.explorer {
            // A modern tab strip can occupy the same row as the buttons.
            // Only classic Explorer with a positively identified ribbon is safe.
            if !self.ribbon {
                return Treatment::Preserve;
            }
            let Some(bottom) = [self.buttons_bottom, self.caption_bottom, self.client_top]
                .into_iter()
                .find(|&v| credible(v))
            else {
                return Treatment::Preserve;
            };
            // Caption controls sometimes end a pixel before the client.
            let mut cut = bottom;
            for v in [self.caption_bottom, self.client_top] {
                if credible(v) && v.abs_diff(bottom) <= (expected / 10).max(2) as u32 {
                    cut = cut.max(v);
                }
            }
            Treatment::Clip(cut)
        } else if !self.ribbon && credible(self.client_top) {
            Treatment::Standard
        } else {
            Treatment::Preserve
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_uses_caption_controls_even_when_client_extends_into_title() {
        for (expected, buttons, client) in [(31, 30, 0), (39, 38, 39), (46, 46, 8), (62, 60, 62)] {
            let m = Measurements {
                explorer: true,
                ribbon: true,
                client_top: client,
                caption_bottom: expected,
                buttons_bottom: buttons,
                expected,
                height: 420,
            };
            assert_eq!(m.treatment(), Treatment::Clip(expected));
        }
    }

    #[test]
    fn integrated_controls_are_not_cut_off() {
        let mut m = Measurements {
            explorer: true,
            ribbon: false,
            client_top: 31,
            caption_bottom: 31,
            buttons_bottom: 30,
            expected: 31,
            height: 420,
        };
        assert_eq!(m.treatment(), Treatment::Preserve);
        m.explorer = false;
        assert_eq!(m.treatment(), Treatment::Standard);
        m.client_top = 1;
        assert_eq!(m.treatment(), Treatment::Preserve);
        m.ribbon = true;
        m.explorer = true;
        m.caption_bottom = 100;
        m.buttons_bottom = 0;
        assert_eq!(m.treatment(), Treatment::Preserve);
        m.client_top = 31;
        m.height = 45;
        assert_eq!(m.treatment(), Treatment::Preserve);
    }
}
