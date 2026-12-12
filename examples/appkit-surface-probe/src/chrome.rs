//! Portable policy for the bounded native chrome proof, not a public API.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Region(pub [f64; 4]); // x, y, width, height; content points, bottom up
impl Region {
    pub fn contains(self, [x, y]: [f64; 2]) -> bool {
        let [left, bottom, width, height] = self.0;
        x.is_finite()
            && y.is_finite()
            && x >= left
            && y >= bottom
            && x < left + width
            && y < bottom + height
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    NativeControl,
    Interactive,
    Drag,
    Content,
}
pub(crate) fn hit(point: [f64; 2], native: &[Region], interactive: Region, drag: Region) -> Hit {
    if native.iter().any(|r| r.contains(point)) {
        Hit::NativeControl
    } else if interactive.contains(point) {
        Hit::Interactive
    } else if drag.contains(point) {
        Hit::Drag
    } else {
        Hit::Content
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Authority {
    ProofWindow,
    BorrowedHost,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Error {
    HostOwned,
    Disposed,
    Unavailable,
}
pub(crate) fn window_access(authority: Authority, disposed: bool) -> Result<(), Error> {
    if disposed {
        Err(Error::Disposed)
    } else if authority == Authority::BorrowedHost {
        Err(Error::HostOwned)
    } else {
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Material {
    Sidebar,
    Content,
}
impl Material {
    pub fn sdk(self) -> (isize, isize) {
        match self {
            Self::Sidebar => (7, 11),
            Self::Content => (18, 14),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Blend {
    BehindWindow,
    WithinWindow,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum State {
    FollowsWindow,
    Active,
    Inactive,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fallback {
    Opaque,
    Strict,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Applied {
    Native,
    Opaque,
}
pub(crate) fn select(
    available: bool,
    reduce_transparency: bool,
    fallback: Fallback,
) -> Result<Applied, Error> {
    if available && !reduce_transparency {
        Ok(Applied::Native)
    } else if fallback == Fallback::Opaque {
        Ok(Applied::Opaque)
    } else {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries_and_control_precedence() {
        let drag = Region([0., 0., 100., 40.]);
        let control = Region([10., 10., 20., 20.]);
        let ui = Region([25., 10., 30., 20.]);
        for (p, expected) in [
            ([10., 10.], Hit::NativeControl),
            ([29.999, 29.999], Hit::NativeControl),
            ([30., 10.], Hit::Interactive),
            ([55., 10.], Hit::Drag),
            ([0., 0.], Hit::Drag),
            ([99.999, 39.999], Hit::Drag),
            ([100., 0.], Hit::Content),
            ([0., 40.], Hit::Content),
            ([-0.001, 0.], Hit::Content),
            ([f64::NAN, 1.], Hit::Content),
            ([f64::INFINITY, 0.], Hit::Content),
        ] {
            assert_eq!(hit(p, &[control], ui, drag), expected);
        }
    }
    #[test]
    fn restrictions_and_explicit_fallback() {
        assert_eq!(
            window_access(Authority::BorrowedHost, false),
            Err(Error::HostOwned)
        );
        assert_eq!(
            window_access(Authority::ProofWindow, true),
            Err(Error::Disposed)
        );
        for available in [false, true] {
            for reduced in [false, true] {
                let native = available && !reduced;
                assert_eq!(
                    select(available, reduced, Fallback::Opaque),
                    Ok(if native {
                        Applied::Native
                    } else {
                        Applied::Opaque
                    })
                );
                assert_eq!(
                    select(available, reduced, Fallback::Strict),
                    if native {
                        Ok(Applied::Native)
                    } else {
                        Err(Error::Unavailable)
                    }
                );
            }
        }
    }
}
