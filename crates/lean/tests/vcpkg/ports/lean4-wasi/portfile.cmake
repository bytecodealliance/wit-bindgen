vcpkg_check_linkage(ONLY_STATIC_LIBRARY)

# The runtime build recipe lives next to the Lean generator so it is shared
# with `crates/lean/runtime/build.sh`.
get_filename_component(RUNTIME_RECIPE "${CURRENT_PORT_DIR}/../../../../runtime" ABSOLUTE)

vcpkg_from_github(
    OUT_SOURCE_PATH SOURCE_PATH
    REPO leanprover/lean4
    REF "v${VERSION}"
    SHA512 a02181667a2bfd90ce91878cc2095d748e3d6bbf35ad314496c2268f43a5428bfbc97bd586261b86b28a3309af08b40e0a0b9cad5d3e51f2336c8cacd7126e79
    HEAD_REF master
    PATCHES "${RUNTIME_RECIPE}/lean-wasi.patch"
)

vcpkg_cmake_configure(
    SOURCE_PATH "${RUNTIME_RECIPE}"
    OPTIONS
        "-DLEAN_SOURCE=${SOURCE_PATH}"
        -DLEAN_GIT_SHA1=611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9
        "-DWASI_SDK=$ENV{WASI_SDK_PATH}"
)
vcpkg_cmake_build(TARGET leanrt LOGFILE_BASE build-leanrt)
vcpkg_cmake_build(TARGET leanInit LOGFILE_BASE build-leanInit)
vcpkg_cmake_build(TARGET leanStd LOGFILE_BASE build-leanStd)

# Same layout as `build.sh`: include/lean/*.h and lib/lib{leanrt,leanInit,leanStd}.a,
# so the installed tree can be used directly as LEAN_WASM_RUNTIME.
file(INSTALL "${CURRENT_BUILDTREES_DIR}/${TARGET_TRIPLET}-rel/lib/libleanrt.a"
             "${CURRENT_BUILDTREES_DIR}/${TARGET_TRIPLET}-rel/lib/libleanInit.a"
             "${CURRENT_BUILDTREES_DIR}/${TARGET_TRIPLET}-rel/lib/libleanStd.a"
     DESTINATION "${CURRENT_PACKAGES_DIR}/lib")
file(INSTALL "${SOURCE_PATH}/src/include/lean" DESTINATION "${CURRENT_PACKAGES_DIR}/include")
file(GLOB generated_headers "${CURRENT_BUILDTREES_DIR}/${TARGET_TRIPLET}-rel/include/lean/*.h")
file(INSTALL ${generated_headers} DESTINATION "${CURRENT_PACKAGES_DIR}/include/lean")

vcpkg_install_copyright(FILE_LIST "${RUNTIME_RECIPE}/LICENSE-LEAN")
