#[no_mangle]
pub extern "C" fn add_i64(a: i64, b: i64) -> i64 {
    a + b
}

#[no_mangle]
pub extern "C" fn add_f64(a: f64, b: f64) -> f64 {
    a + b
}

#[no_mangle]
pub extern "C" fn negate_bool(v: i32) -> i32 {
    if v == 0 { 1 } else { 0 }
}

#[no_mangle]
pub extern "C" fn zero_i64() -> i64 { 7 }

#[no_mangle]
pub extern "C" fn sum3_i64(a: i64, b: i64, c: i64) -> i64 { a + b + c }

#[no_mangle]
pub extern "C" fn sum4_i64(a: i64, b: i64, c: i64, d: i64) -> i64 { a + b + c + d }

#[no_mangle]
pub extern "C" fn mix_i64_f64_bool(a: i64, b: f64, c: i32) -> f64 {
    let mut out = a as f64 + b;
    if c != 0 { out += 1.0; }
    out
}
