cmake_minimum_required(VERSION 3.25)
project(mirrway_usb LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
get_filename_component(repo "../../target/Mirract" ABSOLUTE)
set(core "${repo}/src/Core")
file(STRINGS "${core}/CMakeLists.txt" files REGEX "^    src/.*[.]cpp[)]?$")
list(FILTER files EXCLUDE REGEX "Logging[.]cpp")
list(TRANSFORM files STRIP)
list(TRANSFORM files REPLACE "[)]$" "")
list(TRANSFORM files PREPEND "${core}/")
# Fail closed if the selected device loses its verified filter between probes.
set(capture "${core}/src/Capture/CaptureSession.cpp")
list(REMOVE_ITEM files "${capture}")
file(READ "${capture}" source)
string(REPLACE "for (const auto backend : backend_order) {"
    "for (const auto backend : backend_order) { if (unsafe_filter_stack || backend != UsbBackend::LibUsb0) continue;"
    guarded "${source}")
if(guarded STREQUAL source)
    message(FATAL_ERROR "Missing Mirract preflight anchor")
endif()
file(CONFIGURE OUTPUT CaptureSession.cpp CONTENT "${guarded}" @ONLY)
find_program(RC_EXE rc.exe REQUIRED)
add_custom_command(OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/mirrway.res"
    COMMAND "${RC_EXE}" /nologo /fo mirrway.res "${CMAKE_CURRENT_SOURCE_DIR}/../mirrway.rc"
    DEPENDS ../mirrway.rc VERBATIM)
set_source_files_properties("${CMAKE_CURRENT_BINARY_DIR}/mirrway.res" PROPERTIES EXTERNAL_OBJECT TRUE)
add_executable(mirrway-usb main.cpp "${CMAKE_CURRENT_BINARY_DIR}/mirrway.res" "${CMAKE_CURRENT_BINARY_DIR}/CaptureSession.cpp" ${files})
target_include_directories(mirrway-usb PRIVATE "${core}/src/Capture")
target_compile_options(mirrway-usb PRIVATE /utf-8 /EHsc /permissive-)
target_compile_definitions(mirrway-usb PRIVATE NOMINMAX WIN32_LEAN_AND_MEAN UNICODE _UNICODE IPHONEMIRROR_CORE_EXPORTS IPHONEMIRROR_CORE_VERSION="502a165")
target_include_directories(mirrway-usb PRIVATE "${core}/include" "${core}/src" "${repo}/src/WirelessHost"
    "${repo}/third_party/libusb/include" "${repo}/third_party/libusb-win32/include")
target_link_libraries(mirrway-usb PRIVATE ws2_32 bcrypt setupapi cfgmgr32 advapi32 shell32 mfplat mf mfuuid wmcodecdspuuid d3d11 d3d12 d3dcompiler dcomp dxgi ole32 avrt winhttp delayimp
    "${repo}/third_party/libusb/lib/x64/libusb-1.0.lib" "${repo}/third_party/libusb-win32/lib/x64/libusb0-dynamic.lib")
target_link_options(mirrway-usb PRIVATE /DELAYLOAD:libusb0.dll /DELAYLOAD:libusb-1.0.dll)
