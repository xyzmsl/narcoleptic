pub fn double(value: f32) -> f32 {
    value * 2.0
}

#[derive(Default)]
pub struct Counter {
    value: u32,
}

impl Counter {
    pub fn next(&mut self) -> u32 {
        self.value += 1;
        self.value
    }
}
