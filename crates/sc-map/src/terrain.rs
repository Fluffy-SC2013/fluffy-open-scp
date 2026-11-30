use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Terrain {
    pub side: usize,
    pub side_meters: f64,
    pub sea_level: f64,
    /// Native unsigned height: (world Z + 1024) * 32.
    pub heights: Vec<u16>,
}
impl Terrain {
    /// Import PNG/JPEG; file row zero (north) becomes the final native row.
    /// Eight-bit gray values expand to 16-bit without losing their endpoints.
    pub fn import_image(
        bytes: &[u8],
        side_meters: f64,
        sea_level: f64,
        min_z: f64,
        max_z: f64,
    ) -> Result<Self, String> {
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if width != height || !(2..=2048).contains(&width) {
            return Err("map.terrain.invalidImageDimensions".into());
        }
        let image = image::load_from_memory(bytes)
            .map_err(|e| e.to_string())?
            .to_luma16();
        let mut samples = Vec::with_capacity((width * height) as usize);
        for y in (0..height).rev() {
            for x in 0..width {
                samples.push(image.get_pixel(x, y).0[0]);
            }
        }
        Self::from_grayscale(
            width as usize,
            side_meters,
            sea_level,
            &samples,
            min_z,
            max_z,
        )
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(2..=2048).contains(&self.side)
            || self.heights.len() != self.side * self.side
            || !self.side_meters.is_finite()
            || self.side_meters <= 0.
            || !self.sea_level.is_finite()
            || !(-1024.0..=1023.96875).contains(&self.sea_level)
        {
            return Err("map.terrain.invalidGrid".into());
        }
        Ok(())
    }
    /// Explicit 16-bit grayscale samples, south-first; no implicit image flip.
    pub fn from_grayscale(
        side: usize,
        side_meters: f64,
        sea_level: f64,
        samples: &[u16],
        min_z: f64,
        max_z: f64,
    ) -> Result<Self, String> {
        if !min_z.is_finite()
            || !max_z.is_finite()
            || min_z >= max_z
            || min_z < -1024.
            || max_z > 1023.96875
        {
            return Err("map.terrain.invalidHeightRange".into());
        }
        let terrain = Self {
            side,
            side_meters,
            sea_level,
            heights: samples
                .iter()
                .map(|&v| {
                    ((min_z + f64::from(v) / 65535. * (max_z - min_z) + 1024.) * 32.).round() as u16
                })
                .collect(),
        };
        terrain.validate()?;
        Ok(terrain)
    }
    /// Deterministic value-noise terrain; authoring kernel, not a Maxis shader.
    pub fn noise(
        side: usize,
        side_meters: f64,
        sea_level: f64,
        seed: u32,
        amplitude: f64,
        frequency: f64,
    ) -> Result<Self, String> {
        if !(2..=2048).contains(&side)
            || !amplitude.is_finite()
            || amplitude <= 0.
            || !frequency.is_finite()
            || !(0.001..=1024.).contains(&frequency)
            || sea_level - amplitude < -1024.
            || sea_level + amplitude > 1023.96875
        {
            return Err("map.terrain.invalidNoise".into());
        }
        let hash = |x: u32, y: u32| {
            let n = x.wrapping_mul(668265263) ^ y.wrapping_mul(1442695041) ^ seed;
            let n = (n ^ (n >> 13)).wrapping_mul(1274126177);
            f64::from(n ^ (n >> 16)) / f64::from(u32::MAX)
        };
        let mut samples = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let fx = x as f64 * frequency / side as f64;
                let fy = y as f64 * frequency / side as f64;
                let (ix, iy) = (fx.floor() as u32, fy.floor() as u32);
                let smooth = |v: f64| v * v * (3. - 2. * v);
                let (u, v) = (smooth(fx.fract()), smooth(fy.fract()));
                let a = hash(ix, iy);
                let b = hash(ix + 1, iy);
                let c = hash(ix, iy + 1);
                let d = hash(ix + 1, iy + 1);
                samples.push(
                    ((a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v) * 65535.).round()
                        as u16,
                );
            }
        }
        Self::from_grayscale(
            side,
            side_meters,
            sea_level,
            &samples,
            sea_level - amplitude,
            sea_level + amplitude,
        )
    }
    /// Recompute simulation ground and water thickness after terrain changes.
    pub fn simulation_maps(&self) -> Result<(Vec<i32>, Vec<i32>), String> {
        self.validate()?;
        if self.side % 2 != 0 {
            return Err("map.terrain.requiresEvenGrid".into());
        }
        let mut ground = Vec::new();
        let mut water = Vec::new();
        for y in (0..self.side).step_by(2) {
            for x in (0..self.side).step_by(2) {
                let p = y * self.side + x;
                let raw = ([p, p + 1, p + self.side, p + self.side + 1]
                    .iter()
                    .map(|&i| i32::from(self.heights[i]))
                    .sum::<i32>()
                    + 2)
                    / 4
                    - 1;
                let raw = raw.max(0);
                ground.push(raw);
                water.push((((self.sea_level + 1024.) * 32.).round() as i32 - 48 - raw).max(0));
            }
        }
        Ok((ground, water))
    }
    /// Local editor stamp in world metres; errors leave the field intact.
    pub fn brush(
        &mut self,
        center: [f64; 2],
        radius: f64,
        delta_meters: f64,
    ) -> Result<(), String> {
        self.validate()?;
        if !delta_meters.is_finite() {
            return Err("map.terrain.invalidBrush".into());
        }
        let half = self.side_meters / 2.;
        let edits = sc_properties::region_state::edit::round_stamp(
            self.side,
            [-half, -half, half, half],
            center,
            radius,
            0,
        )?;
        for edit in edits {
            let i = edit.y * self.side + edit.x;
            let x = (edit.x as f64 + 0.5) * self.side_meters / self.side as f64 - half;
            let y = (edit.y as f64 + 0.5) * self.side_meters / self.side as f64 - half;
            let weight = (1. - (x - center[0]).hypot(y - center[1]) / radius).max(0.);
            self.heights[i] = (f64::from(self.heights[i]) + delta_meters * 32. * weight)
                .round()
                .clamp(0., 65535.) as u16;
        }
        Ok(())
    }
}
