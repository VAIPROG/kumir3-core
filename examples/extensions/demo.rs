//! Build with rustc --edition=2024 --crate-type=cdylib demo.rs
/// Count Unicode scalar values without sharing the Rust allocator.
///
/// # Safety
/// The caller supplies disjoint buffers valid for the indicated lengths.
/// The input remains readable and output writable until the function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kumir3_call_v1(
    input: *const u8,
    len: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    // SAFETY: the host owns and validates both buffers for this call.
    let bytes = unsafe { std::slice::from_raw_parts(input, len) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return -1;
    };
    let answer = text.chars().count().to_string();
    if answer.len() > capacity {
        return -2;
    }
    // SAFETY: answer is a separate allocation and capacity was checked above.
    unsafe { std::ptr::copy_nonoverlapping(answer.as_ptr(), output, answer.len()) };
    answer.len() as isize
}
