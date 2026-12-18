# Builds the Lean 4.36 runtime and `Init` for WASI. Use the `lean4-wasi` vcpkg
# port rather than invoking this directly; it applies `lean-wasi.patch` to the Lean sources.
cmake_minimum_required(VERSION 3.21)
project(LeanWasiRuntime LANGUAGES C CXX)

set(LEAN_SOURCE "" CACHE PATH "Patched checkout of lean4 v4.36.0")
set(LEAN_GIT_SHA1 "" CACHE STRING "Commit of the checkout")
set(WASI_SDK "" CACHE PATH "wasi-sdk root")

set(LEAN_VERSION_MAJOR 4)
set(LEAN_VERSION_MINOR 36)
set(LEAN_VERSION_PATCH 0)
set(LEAN_VERSION_IS_RELEASE 1)
set(LEAN_VERSION_STRING "4.36.0")
set(LEAN_PLATFORM_TARGET "${CMAKE_C_COMPILER_TARGET}")
set(LEAN_MANUAL_ROOT "https://lean-lang.org/doc/reference/4.36.0/")
set(LEAN_IS_STAGE0 "#define LEAN_IS_STAGE0 0")
set(GIT_SHA1 "${LEAN_GIT_SHA1}")
configure_file("${LEAN_SOURCE}/src/version.h.in" include/lean/version.h @ONLY)
configure_file("${LEAN_SOURCE}/src/config.h.in" include/lean/config.h @ONLY)
configure_file("${LEAN_SOURCE}/src/githash.h.in" include/githash.h @ONLY)

set(STAGE 1)
# Without mimalloc. Single threaded unless the target has threads (wasm32-wasip3).
set(USE_MIMALLOC OFF)
option(LEAN_WASI_THREADS "Build the runtime with threads" OFF)
if(LEAN_WASI_THREADS)
  add_compile_definitions(LEAN_MULTI_THREAD)
endif()
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/lib")
set(CMAKE_CXX_STANDARD 20)
include_directories("${CMAKE_BINARY_DIR}/include" "${LEAN_SOURCE}/src/include" "${LEAN_SOURCE}/src")
add_compile_definitions(LEAN_EXPORTING NDEBUG LEAN_WASI)
include_directories("${CMAKE_CURRENT_SOURCE_DIR}/wasi-compat")
add_compile_options(-ffunction-sections -fdata-sections)
add_subdirectory("${LEAN_SOURCE}/src/runtime" runtime)
set_target_properties(leanrt_initial-exec PROPERTIES EXCLUDE_FROM_ALL TRUE)

# Process operations are unavailable on WASI.
get_target_property(runtime_sources leanrt SOURCES)
list(REMOVE_ITEM runtime_sources process.cpp)
set_property(TARGET leanrt PROPERTY SOURCES "${runtime_sources};${CMAKE_CURRENT_SOURCE_DIR}/wasi-compat/process.cpp")

file(GLOB_RECURSE INIT_C "${LEAN_SOURCE}/stage0/stdlib/Init/*.c")
add_library(leanInit STATIC "${LEAN_SOURCE}/stage0/stdlib/Init.c" ${INIT_C})
file(GLOB_RECURSE STD_C "${LEAN_SOURCE}/stage0/stdlib/Std/*.c")
add_library(leanStd STATIC "${LEAN_SOURCE}/stage0/stdlib/Std.c" ${STD_C})
