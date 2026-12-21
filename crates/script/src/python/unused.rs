#[unsafe(no_mangle)]
extern "C" fn ffi_call() {
    std::process::abort()
}
#[unsafe(no_mangle)]
extern "C" fn ffi_closure_alloc() {
    std::process::abort()
}
#[unsafe(no_mangle)]
extern "C" fn ffi_closure_free() {
    std::process::abort()
}
#[unsafe(no_mangle)]
extern "C" fn ffi_get_struct_offsets() {
    std::process::abort()
}
#[unsafe(no_mangle)]
extern "C" fn ffi_prep_cif() {
    std::process::abort()
}
#[unsafe(no_mangle)]
extern "C" fn ffi_prep_cif_var() {
    std::process::abort()
}
#[unsafe(no_mangle)]
static ffi_type_double: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_float: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_pointer: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_sint16: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_sint32: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_sint64: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_sint8: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_uint16: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_uint32: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_uint64: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_uint8: [usize; 4] = [0; 4];
#[unsafe(no_mangle)]
static ffi_type_void: [usize; 4] = [0; 4];
