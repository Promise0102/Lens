add_library(lume-dock-runtime STATIC
  platform/windows/dock/dock_sources.cpp
  platform/windows/dock/dock_desktop_layer.cpp
  platform/windows/dock/dock_window.cpp
  platform/windows/dock/launchpad_window.cpp)
target_include_directories(lume-dock-runtime PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(lume-dock-runtime PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00 WINVER=0x0A00)
target_link_libraries(lume-dock-runtime PUBLIC lume-core lume-widget-ui lume-widget-material lume-organizer-view
  PRIVATE user32 gdi32 shell32 ole32 oleaut32 uuid dwmapi version comctl32 shcore)
lume_enable_native_warnings(lume-dock-runtime)
add_library(lume-dock-session STATIC apps/shell/dock_session.cpp apps/shell/control_center_appearance.cpp platform/windows/taskbar_middle_close.cpp)
target_include_directories(lume-dock-session PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(lume-dock-session PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00 WINVER=0x0A00)
target_link_libraries(lume-dock-session PUBLIC lume-dock-runtime lume-platform-windows PRIVATE lume-minimize-animation-runtime lume-taskbar-windows gdiplus shell32 ole32 oleaut32 uuid dwmapi iphlpapi imm32 windowscodecs)
lume_enable_native_warnings(lume-dock-session)

# Control center opened from the Dock's right end (native panel + system controls).
set(_wdbm "${CMAKE_CURRENT_SOURCE_DIR}/vendor/wireless-battery/src")
add_library(lumadesk-device-battery STATIC
  "${_wdbm}/hid.cpp" "${_wdbm}/drivers/mchose.cpp" "${_wdbm}/drivers/aula.cpp"
  "${_wdbm}/drivers/vgn_client.cpp"
  platform/windows/control_center/peripheral_power.cpp)
target_include_directories(lumadesk-device-battery PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_features(lumadesk-device-battery PRIVATE cxx_std_17)
target_compile_definitions(lumadesk-device-battery PRIVATE UNICODE _UNICODE NOMINMAX _WIN32_WINNT=0x0A00 WINVER=0x0A00)
if(MSVC)
  target_compile_options(lumadesk-device-battery PRIVATE /utf-8)
endif()
target_link_libraries(lumadesk-device-battery PRIVATE hid setupapi ole32)
add_library(lume-control-center STATIC
  platform/windows/control_center/control_center_window.cpp
  platform/windows/control_center/tray_panel.cpp
  platform/windows/control_center/tray_icon_source.cpp
  platform/windows/control_center/tray_input_guard.cpp
  platform/windows/control_center/tray_panel_surface.cpp
  platform/windows/control_center/system_controls.cpp
  platform/windows/control_center/network_controls.cpp)
target_include_directories(lume-control-center PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(lume-control-center PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00 WINVER=0x0A00)
target_link_libraries(lume-control-center PRIVATE lume-core lume-window-surface lume-widget-ui lume-widget-material lume-native-calendar
  lumadesk-device-battery lume-platform-windows user32 ole32 oleaut32 shell32 dwmapi d3d11 wlanapi dxva2 wbemuuid iphlpapi runtimeobject uuid)
lume_enable_native_warnings(lume-control-center)
target_link_libraries(lume-dock-session PRIVATE lume-control-center)
