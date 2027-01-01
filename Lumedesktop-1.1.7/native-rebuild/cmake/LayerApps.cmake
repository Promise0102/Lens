# Executables, their link order and staged assets.
# Statements keep their original relative order; a library sits in the highest
# layer any of its sources belong to.

add_executable(LumeLauncher WIN32 apps/launcher/main.cpp platform/windows/lume_app.rc)

add_executable(LumeShell WIN32 platform/windows/lume_app.rc)
set_target_properties(LumeShell PROPERTIES OUTPUT_NAME "Lens" LINKER_LANGUAGE CXX)
if(MSVC)
  # The Windows entry point is a Rust archive member. Preserve CRT startup.
  target_link_options(LumeShell PRIVATE /INCLUDE:WinMain /ENTRY:WinMainCRTStartup)
endif()

# Brim runs in-process and needs only the Rust DLL. Remove the three outputs
# of the retired managed bridge on incremental builds.
add_custom_target(lens-brim
  COMMAND "${CMAKE_COMMAND}" -E env "RUSTFLAGS=-C target-feature=+crt-static"
          "${LENS_CARGO}" build --manifest-path "${lens_rust_root}/Cargo.toml"
          --release --locked -p lens-brim --target "${lens_rust_target}"
          --target-dir "${lens_cargo_dir}"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${CMAKE_CURRENT_BINARY_DIR}/Brim"
  COMMAND "${CMAKE_COMMAND}" -E rm -f
          "${CMAKE_CURRENT_BINARY_DIR}/Brim/Lens.Brim.dll"
          "${CMAKE_CURRENT_BINARY_DIR}/Brim/Lens.Brim.runtimeconfig.json"
          "${CMAKE_CURRENT_BINARY_DIR}/Brim/Lens.Brim.deps.json"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${lens_cargo_dir}/${lens_rust_target}/release/lens_brim.dll"
          "${CMAKE_CURRENT_BINARY_DIR}/Brim/lens_brim.dll"
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/Brim/lens_brim.dll"
  VERBATIM)
add_dependencies(LumeShell lens-brim)

# Metadata alone does not register identity. A trusted signed identity package
# can be supplied to the installer for normal per-user registration.
option(LUME_NOTIFICATION_IDENTITY "Build optional desktop notification identity metadata" ON)
if(WIN32 AND MSVC AND LUME_NOTIFICATION_IDENTITY)
  set(LUME_NOTIFICATION_IDENTITY_NAME "Lume.Desktop.NotificationIdentity")
  set(LUME_NOTIFICATION_IDENTITY_PUBLISHER "CN=LumeDesktop" CACHE STRING "Exact subject of the trusted notification identity signing certificate")
  string(STRIP "${LUME_NOTIFICATION_IDENTITY_PUBLISHER}" lume_identity_publisher_trimmed)
  if(lume_identity_publisher_trimmed STREQUAL "")
    message(FATAL_ERROR "LUME_NOTIFICATION_IDENTITY_PUBLISHER must not be empty")
  endif()
  set(LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML "${LUME_NOTIFICATION_IDENTITY_PUBLISHER}")
  string(REPLACE "&" "&amp;" LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML}")
  string(REPLACE "<" "&lt;" LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML}")
  string(REPLACE ">" "&gt;" LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML}")
  string(REPLACE "\"" "&quot;" LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_XML}")
  set(LUME_NOTIFICATION_IDENTITY_PUBLISHER_JSON "${LUME_NOTIFICATION_IDENTITY_PUBLISHER}")
  string(REPLACE "\\" "\\\\" LUME_NOTIFICATION_IDENTITY_PUBLISHER_JSON "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_JSON}")
  string(REPLACE "\"" "\\\"" LUME_NOTIFICATION_IDENTITY_PUBLISHER_JSON "${LUME_NOTIFICATION_IDENTITY_PUBLISHER_JSON}")
  set(LUME_NOTIFICATION_IDENTITY_APP_ID "LumeShell")
  set(LUME_NOTIFICATION_IDENTITY_VERSION "${PROJECT_VERSION}.0")
  # An unchanged, already signed sparse identity can be reused for an unsigned
  # local installer. This is separate from all product/installer version fields.
  set(LUME_NOTIFICATION_IDENTITY_REUSE_VERSION "" CACHE STRING "Validated signed identity version reused by the packaging script")
  if(NOT LUME_NOTIFICATION_IDENTITY_REUSE_VERSION STREQUAL "")
    if(NOT LUME_NOTIFICATION_IDENTITY_REUSE_VERSION MATCHES "^[0-9]+\\.[0-9]+\\.[0-9]+\\.[0-9]+$")
      message(FATAL_ERROR "Invalid notification identity reuse version")
    endif()
    set(LUME_NOTIFICATION_IDENTITY_VERSION "${LUME_NOTIFICATION_IDENTITY_REUSE_VERSION}")
  endif()
  set(lume_identity_source "${CMAKE_CURRENT_SOURCE_DIR}/packaging/notification-identity")
  set(lume_identity_output "${CMAKE_BINARY_DIR}/notification-identity")
  file(MAKE_DIRECTORY "${lume_identity_output}/Assets" "${CMAKE_BINARY_DIR}/Assets" "${CMAKE_BINARY_DIR}/generated")
  configure_file("${lume_identity_source}/LumeShell.exe.manifest.in"
    "${CMAKE_BINARY_DIR}/generated/LumeShell.notification-identity.manifest" @ONLY)
  target_sources(LumeShell PRIVATE "${CMAKE_BINARY_DIR}/generated/LumeShell.notification-identity.manifest")
  configure_file("${lume_identity_source}/AppxManifest.xml.in" "${lume_identity_output}/AppxManifest.xml" @ONLY)
  configure_file("${lume_identity_source}/identity-config.json.in" "${lume_identity_output}/identity-config.json" @ONLY)
  foreach(identity_file IN ITEMS README.md Identity-Common.ps1 Register-NotificationIdentity.ps1 Remove-NotificationIdentity.ps1)
    configure_file("${lume_identity_source}/${identity_file}" "${lume_identity_output}/${identity_file}" COPYONLY)
  endforeach()
  foreach(identity_asset IN ITEMS Square44x44Logo.png Square150x150Logo.png StoreLogo.png)
    configure_file("${lume_identity_source}/Assets/${identity_asset}" "${lume_identity_output}/Assets/${identity_asset}" COPYONLY)
    # Sparse application visual assets also resolve against ExternalLocation.
    # Keep the manifest's Assets paths present beside the application executable.
    configure_file("${lume_identity_source}/Assets/${identity_asset}" "${CMAKE_BINARY_DIR}/Assets/${identity_asset}" COPYONLY)
  endforeach()
endif()

add_executable(LumeMusicHost WIN32 apps/music-host/main.cpp platform/windows/lume_app.rc)

add_executable(LumeSetupShutdown WIN32 apps/setup-shutdown/main.cpp platform/windows/lume_app.rc)
target_link_libraries(LumeSetupShutdown PRIVATE lume-installer-shutdown lume-music-accounts shell32)
if(MINGW)
  target_link_options(LumeSetupShutdown PRIVATE -static)
endif()
lume_enable_native_warnings(LumeSetupShutdown)

foreach(target IN ITEMS LumeLauncher LumeShell LumeMusicHost)
  if(MINGW)
    target_link_options(${target} PRIVATE -static)
  endif()
  target_compile_definitions(${target} PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX)
  lume_enable_native_warnings(${target})
endforeach()
target_link_libraries(LumeShell PRIVATE lume-core)
target_link_libraries(LumeShell PRIVATE lume-platform-windows)
target_link_libraries(LumeMusicHost PRIVATE lume-music-host-runtime lume-music-host-audio shell32 ole32)
target_link_libraries(LumeShell PRIVATE lume-native-clock)
add_dependencies(LumeShell lume-material-dll)

# The helper and disposable fault-injection fixture must never share
# a Cargo output path, even when Ninja builds both targets concurrently.
function(lens_add_icon_host name fixture)
  set(target_dir "${lens_cargo_dir}")
  set(flags)
  if(fixture)
    set(target_dir "${CMAKE_BINARY_DIR}/cargo-icon-fixture")
    set(flags --features fixture)
  endif()
  set(archive "${target_dir}/${lens_rust_target}/release/lens_icon_host.lib")
  add_custom_target(${name}-cargo
    COMMAND "${CMAKE_COMMAND}" -E env "RUSTFLAGS=-C target-feature=+crt-static"
            "${LENS_CARGO}" build --release --locked -p lens-icon-host
            --target "${lens_rust_target}" --target-dir "${target_dir}" ${flags}
    WORKING_DIRECTORY "${lens_rust_root}"
    BYPRODUCTS "${archive}" VERBATIM)
  add_executable(${name} WIN32 "${PROJECT_SOURCE_DIR}/platform/windows/lume_app.rc")
  add_dependencies(${name} ${name}-cargo)
  set_target_properties(${name} PROPERTIES LINKER_LANGUAGE CXX RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
  target_compile_definitions(${name} PRIVATE LENS_ICON_HELPER)
  target_link_options(${name} PRIVATE /INCLUDE:WinMain /ENTRY:WinMainCRTStartup)
  target_link_libraries(${name} PRIVATE "${archive}" libcmt kernel32 ntdll userenv ws2_32 dbghelp
    shell32 windowscodecs ole32 oleaut32 uuid runtimeobject user32 gdi32)
endfunction()

set_property(SOURCE platform/windows/lume_app.rc APPEND PROPERTY OBJECT_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/packaging/Lume-Prism.ico")
lens_add_icon_host(LumeIconHost OFF)
target_link_libraries(LumeShell PRIVATE lume-page-window)
target_link_libraries(LumeShell PRIVATE lume-desktop-application)
add_custom_target(lume-ui-assets ALL
  # Ninja must know who generates this included header, so a UI-only edit
  # rebuilds the compiled manifest in the same invocation after staging.
  BYPRODUCTS "${CMAKE_BINARY_DIR}/generated/ui_integrity_manifest.h"
  COMMAND ${CMAKE_COMMAND} -DUI_BROWSER=${LENS_WEBVIEW_VERIFICATION} -DUI_SOURCE=${CMAKE_CURRENT_SOURCE_DIR}/ui -DUI_DESTINATION=${CMAKE_BINARY_DIR}/ui -DUI_INTEGRITY_HEADER=${CMAKE_BINARY_DIR}/generated/ui_integrity_manifest.h -P ${CMAKE_CURRENT_SOURCE_DIR}/cmake/StageUi.cmake)
if(LENS_WEBVIEW_VERIFICATION)
  add_custom_target(lens-browser-fixtures
  COMMAND ${CMAKE_COMMAND} -E copy_if_different "${LUME_WEBVIEW2_PACKAGE}/build/native/x64/WebView2Loader.dll" "${CMAKE_BINARY_DIR}/WebView2Loader.dll"
  COMMAND ${CMAKE_COMMAND} -E copy_if_different "${LUME_WEBVIEW2_PACKAGE}/LICENSE.txt" "${CMAKE_BINARY_DIR}/WebView2-LICENSE.txt"
  COMMAND ${CMAKE_COMMAND} -E copy_if_different "${LUME_WEBVIEW2_PACKAGE}/NOTICE.txt" "${CMAKE_BINARY_DIR}/WebView2-NOTICE.txt")
  add_dependencies(lume-ui-assets lens-browser-fixtures)
endif()
add_dependencies(lume-ui-assets lens-cargo-core)
add_dependencies(LumeShell lume-ui-assets)
add_dependencies(lume-ui-integrity lume-ui-assets)
add_dependencies(LumeShell LumeMinimizeHost)
add_custom_target(lume-taskbar-assets ALL
  COMMAND ${CMAKE_COMMAND}
    "-DTASKBAR_SOURCE=${lume_taskbar_source}"
    -DTASKBAR_DESTINATION=${CMAKE_BINARY_DIR}/taskbar-runtime
    -P ${CMAKE_CURRENT_SOURCE_DIR}/cmake/StageTaskbar.cmake)
add_dependencies(LumeShell lume-taskbar-assets)
