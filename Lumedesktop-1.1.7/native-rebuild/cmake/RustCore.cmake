# Cargo owns Rust source dependency tracking. Keep its artifacts with this build
# so running cargo test or building another configuration cannot replace them.
find_program(LENS_CARGO cargo REQUIRED)
get_filename_component(lens_rust_root "${CMAKE_CURRENT_LIST_DIR}/../../../rust" ABSOLUTE)
set(lens_cargo_dir "${CMAKE_BINARY_DIR}/cargo")
set(lens_rust_target "x86_64-pc-windows-msvc")
set(lens_rust_lib "${lens_cargo_dir}/${lens_rust_target}/release/lens_shell.lib")
set(lens_shell_bins --lib)
if(LENS_WEBVIEW_VERIFICATION)
  list(APPEND lens_shell_bins --bin home_view)
endif()
add_custom_target(lens-cargo-core
  # Explicit target keeps the host's proc macros and build scripts off /MT.
  COMMAND "${CMAKE_COMMAND}" -E env "RUSTFLAGS=-C target-feature=+crt-static"
          "${LENS_CARGO}" build --release --locked -p lens-shell ${lens_shell_bins}
          --target "${lens_rust_target}" --target-dir "${lens_cargo_dir}"
  WORKING_DIRECTORY "${lens_rust_root}"
  BYPRODUCTS "${lens_rust_lib}"
  VERBATIM)

if(LENS_WEBVIEW_VERIFICATION)
  add_custom_command(TARGET lens-cargo-core POST_BUILD
    COMMAND "${lens_cargo_dir}/${lens_rust_target}/release/home_view.exe" --check
    WORKING_DIRECTORY "${lens_rust_root}" VERBATIM)
endif()
add_library(lens-rust-core STATIC IMPORTED GLOBAL)
set_target_properties(lens-rust-core PROPERTIES IMPORTED_LOCATION "${lens_rust_lib}")
add_dependencies(lens-rust-core lens-cargo-core)
# rustc --print native-static-libs on x86_64-pc-windows-msvc
target_link_libraries(lens-rust-core INTERFACE kernel32 ntdll userenv ws2_32 dbghelp gdiplus gdi32 user32 dwmapi synchronization)
