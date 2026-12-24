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
add_compile_definitions(LEAN_EXPORTING NDEBUG LEAN_WASI _WASI_EMULATED_MMAN _WASI_EMULATED_GETPID)
include_directories("${CMAKE_CURRENT_SOURCE_DIR}/wasi-compat")
add_compile_options(-ffunction-sections -fdata-sections)
if(CMAKE_C_COMPILER_TARGET STREQUAL "wasm32-wasip1")
  add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:-fignore-exceptions>")
else()
  add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:-fwasm-exceptions>")
endif()
add_subdirectory("${LEAN_SOURCE}/src/runtime" runtime)
set_target_properties(leanrt_initial-exec PROPERTIES EXCLUDE_FROM_ALL TRUE)

# Process operations are unavailable on WASI.
get_target_property(runtime_sources leanrt SOURCES)
list(REMOVE_ITEM runtime_sources process.cpp)
set_property(TARGET leanrt PROPERTY SOURCES "${runtime_sources};${CMAKE_CURRENT_SOURCE_DIR}/wasi-compat/process.cpp")
if(CMAKE_C_COMPILER_TARGET STREQUAL "wasm32-wasip1")
  target_sources(leanrt PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/wasi-compat/noexcept.c")
endif()

file(GLOB_RECURSE INIT_C "${LEAN_SOURCE}/stage0/stdlib/Init/*.c")
add_library(leanInit STATIC "${LEAN_SOURCE}/stage0/stdlib/Init.c" ${INIT_C})
file(GLOB_RECURSE STD_C "${LEAN_SOURCE}/stage0/stdlib/Std/*.c")
add_library(leanStd STATIC "${LEAN_SOURCE}/stage0/stdlib/Std.c" ${STD_C})

file(GLOB_RECURSE LEAN_CORE_C "${LEAN_SOURCE}/stage0/stdlib/Lean/*.c")
add_library(leanCore STATIC ${LEAN_CORE_C})
add_subdirectory("${LEAN_SOURCE}/src/util" util)
add_subdirectory("${LEAN_SOURCE}/src/kernel" kernel)
add_subdirectory("${LEAN_SOURCE}/src/library" library)
add_subdirectory("${LEAN_SOURCE}/src/library/constructions" constructions)
add_subdirectory("${LEAN_SOURCE}/src/initialize" initialize)
add_library(leanCpp STATIC
    $<TARGET_OBJECTS:util>
    $<TARGET_OBJECTS:kernel>
    $<TARGET_OBJECTS:library>
    $<TARGET_OBJECTS:constructions>
    $<TARGET_OBJECTS:initialize>)

set(LEAN_JSON_MODULES
    Lean/Data/Json/Basic
    Lean/Data/Json/Parser
    Lean/Data/Json/Printer
    Lean/Data/Json/FromToJson/Basic
    Lean/Data/Format
    Lean/Data/Options
    Lean/Data/KVMap
    Lean/Data/NameMap/Basic
    Lean/Data/Name
    Lean/Data/SSet
    Lean/Data/SMap
    Lean/Data/PersistentHashMap
    Lean/Data/Iterators/Producers/PersistentHashMap
    Lean/ImportingFlag)
set(JSON_C)
foreach(module IN LISTS LEAN_JSON_MODULES)
    list(APPEND JSON_C "${LEAN_SOURCE}/stage0/stdlib/${module}.c")
endforeach()
add_library(leanJson STATIC ${JSON_C})
foreach(target leanInit leanStd leanJson)
    target_compile_options(${target} PRIVATE -fno-inline-functions)
endforeach()
