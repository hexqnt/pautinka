use emath::Vec2;

#[expect(
    clippy::imprecise_flops,
    reason = "Промежуточный f64 покрывает диапазон квадратов f32 и сохраняет точность при возврате f32"
)]
pub(crate) fn length(vector: Vec2) -> f32 {
    let x = f64::from(vector.x);
    let y = f64::from(vector.y);
    (x * x + y * y).sqrt() as f32
}

pub(crate) fn unit(vector: Vec2) -> Vec2 {
    let length = vector.length();
    if length > 0.0 {
        vector / length
    } else {
        Vec2::ZERO
    }
}
