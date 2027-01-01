//! Binary layout of LumeStudioSettings shared by the settings model and
//! LumeGlass.dll. Also compiled as a no_std module in the material renderer.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Studio {
    size: u32,
    pub(super) first: [f32; 9],
    pub(super) edge: u32,
    pub(super) rest: [f32; 22],
}

const _: () = assert!(size_of::<Studio>() == 132 && core::mem::offset_of!(Studio, edge) == 40);

impl Studio {
    pub(super) fn sanitized(mut self) -> Self {
        // Keep the panel order in material_api.h. The lower bound is also
        // the legacy fallback for a NaN supplied through the native ABI.
        const FIRST: [(f32, f32); 9] = [
            (1., 80.),
            (1., 4.),
            (0., 0.2),
            (0., 50.), // refraction
            (0., 255.),
            (0., 255.),
            (0., 255.),
            (0., 1.),   // tint
            (1., 200.), // blur
        ];
        const PERCENT: (f32, f32) = (0., 100.);
        const REST: [(f32, f32); 22] = [
            (-180., 180.),
            (0., 120.),
            PERCENT,
            PERCENT,
            PERCENT,
            PERCENT, // glare
            PERCENT,
            PERCENT,
            PERCENT, // Fresnel
            PERCENT,
            (0., 10.),
            PERCENT,
            PERCENT,
            (0., 5.),
            PERCENT, // dark edge
            PERCENT,
            (2., 100.),
            (-20., 20.),
            (-20., 20.), // shadow
            PERCENT,
            PERCENT,
            PERCENT, // frost
        ];
        self.size = size_of::<Studio>() as u32;
        self.edge = u32::from(self.edge != 0);
        for (value, (low, high)) in self
            .first
            .iter_mut()
            .zip(FIRST)
            .chain(self.rest.iter_mut().zip(REST))
        {
            *value = if value.is_nan() || *value < low {
                low
            } else {
                value.min(high)
            };
        }
        self
    }
}

#[cfg(test)]
#[test]
fn native_settings_keep_special_ranges_and_default_invalid_numbers_to_minimum() {
    let mut s = Studio {
        edge: 3,
        ..Studio::default()
    };
    s.first = [80., 1.4, 0.3, 70., 255., 300., -1., 0.8, f32::NAN];
    s.rest = [f32::INFINITY; 22];
    s.rest[17] = f32::NAN;
    let s = s.sanitized();
    assert_eq!(s.size, 132);
    assert_eq!(s.edge, 1);
    assert_eq!(s.first, [80., 1.4, 0.2, 50., 255., 255., 0., 0.8, 1.]);
    assert_eq!(
        (
            s.rest[0], s.rest[1], s.rest[10], s.rest[13], s.rest[17], s.rest[18]
        ),
        (180., 120., 10., 5., -20., 20.)
    );
}
