//! The browser calls three plain functions. That is little enough to need no binding generator.
//!
//! The page writes a JSON request into memory from [`allocate`], calls [`run`] and reads the response from the
//! returned address.

/// Reserves `length` bytes. Free them with [`release`].
#[unsafe(no_mangle)]
pub extern "C" fn allocate(length: usize) -> *mut u8 {
    Box::into_raw(vec![0_u8; length].into_boxed_slice()).cast()
}

/// # Safety
/// `address` and `length` must come from [`allocate`] or [`run`], and may be released only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn release(address: *mut u8, length: usize) {
    // SAFETY: the caller guarantees that this is a boxed slice of exactly this length.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(address, length)) });
}

/// Answers the request at `address`. The result holds the response's address in its high 32 bits and its length in
/// its low 32 bits.
///
/// # Safety
/// `address` and `length` must describe memory from [`allocate`] that the page has filled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(address: *const u8, length: usize) -> u64 {
    // SAFETY: the caller guarantees that the memory is valid for `length` bytes.
    let request = unsafe { std::slice::from_raw_parts(address, length) };
    let response = claimgraph_core::run(&String::from_utf8_lossy(request)).into_bytes().into_boxed_slice();
    let length = response.len() as u64;
    let address = Box::into_raw(response).cast::<u8>() as usize as u64;
    address << 32 | length
}
