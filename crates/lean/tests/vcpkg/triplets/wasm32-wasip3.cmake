# Requires WASI_SDK_PATH to point at a wasi-sdk install. Uses wasi-sdk's experimental
# cooperative-threads sysroot, where pthreads are built on the component model's threads.
set(VCPKG_TARGET_ARCHITECTURE wasm32)
set(VCPKG_CRT_LINKAGE static)
set(VCPKG_LIBRARY_LINKAGE static)
set(VCPKG_CMAKE_SYSTEM_NAME WASI)
set(VCPKG_CHAINLOAD_TOOLCHAIN_FILE "$ENV{WASI_SDK_PATH}/share/cmake/wasi-sdk-p3.cmake")
set(VCPKG_CXX_FLAGS "-fwasm-exceptions --sysroot=$ENV{WASI_SDK_PATH}/share/wasi-sysroot/experimental-coop-threads")
set(VCPKG_C_FLAGS "--sysroot=$ENV{WASI_SDK_PATH}/share/wasi-sysroot/experimental-coop-threads")
set(VCPKG_BUILD_TYPE release)
set(VCPKG_ENV_PASSTHROUGH WASI_SDK_PATH)
