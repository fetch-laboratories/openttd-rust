# Native targets and Emscripten only: enabling Rust must never silently select the C++ fallback.
if(NOT EMSCRIPTEN AND (CMAKE_CROSSCOMPILING OR NOT CMAKE_HOST_SYSTEM_NAME STREQUAL CMAKE_SYSTEM_NAME))
    message(FATAL_ERROR "The Rust build requires a supported native target or Emscripten")
endif()
find_program(CARGO_EXECUTABLE cargo REQUIRED)
find_program(RUSTC_EXECUTABLE rustc REQUIRED)
execute_process(COMMAND "${RUSTC_EXECUTABLE}" -vV WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    OUTPUT_VARIABLE RUST_VERSION RESULT_VARIABLE RUST_RESULT)
file(READ "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" RUST_TOOLCHAIN)
string(REGEX MATCH "channel = \"([^\"]+)\"" _ "${RUST_TOOLCHAIN}")
set(RUST_PIN "${CMAKE_MATCH_1}")
string(REGEX MATCH "release: ([^\r\n]+)" _ "${RUST_VERSION}")
if(NOT RUST_RESULT EQUAL 0 OR NOT CMAKE_MATCH_1 STREQUAL RUST_PIN)
    message(FATAL_ERROR "Rust compiler must match rust-toolchain.toml (${RUST_PIN})")
endif()
string(REGEX MATCH "host: ([^\r\n]+)" _ "${RUST_VERSION}")
set(RUST_HOST "${CMAKE_MATCH_1}")
set(RUST_TARGET "${RUST_HOST}")
set(RUST_REQUIRED_POINTER_BYTES 8)
set(RUST_CRT native-default)
set(RUST_EFFECTIVE_FLAGS "")
set(RUST_ARCHIVE_NAME libopenttd_kernels.a)
set(RUST_BUILD_ENV "CARGO_TARGET_DIR=${CMAKE_BINARY_DIR}/cargo" "RUSTC=${RUSTC_EXECUTABLE}")
if(EMSCRIPTEN)
    set(RUST_TARGET wasm32-unknown-emscripten)
    set(RUST_REQUIRED_POINTER_BYTES 4)
    set(RUST_ARCH_CHECK "defined(__wasm32__)")
    set(RUST_PLATFORM_CHECK "defined(__EMSCRIPTEN__)")
    set(RUST_CHECK_HEADERS "")
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    if(RUST_HOST STREQUAL "x86_64-unknown-linux-gnu")
        set(RUST_ARCH_CHECK "defined(__x86_64__)")
    elseif(RUST_HOST STREQUAL "aarch64-unknown-linux-gnu")
        set(RUST_ARCH_CHECK "defined(__aarch64__)")
    else()
        message(FATAL_ERROR "Unsupported native Linux Rust host: ${RUST_HOST}")
    endif()
    set(RUST_PLATFORM_CHECK "defined(__linux__) && defined(__GLIBC__)")
    set(RUST_CHECK_HEADERS "#include <features.h>")
elseif(CMAKE_SYSTEM_NAME STREQUAL "Darwin")
    if(NOT RUST_HOST STREQUAL "aarch64-apple-darwin" OR
       NOT CMAKE_OSX_ARCHITECTURES STREQUAL "arm64")
        message(FATAL_ERROR "The Rust build requires native macOS with exactly CMAKE_OSX_ARCHITECTURES=arm64; universal and Intel targets are unsupported")
    endif()
    if(CMAKE_OSX_DEPLOYMENT_TARGET VERSION_LESS "11.0")
        message(FATAL_ERROR "Rust macOS arm64 requires a deployment target of at least 11.0")
    endif()
    if(IS_ABSOLUTE "${CMAKE_OSX_SYSROOT}")
        set(RUST_SDKROOT "${CMAKE_OSX_SYSROOT}")
    else()
        if(CMAKE_OSX_SYSROOT)
            set(RUST_SDK_NAME "${CMAKE_OSX_SYSROOT}")
        else()
            set(RUST_SDK_NAME macosx)
        endif()
        execute_process(COMMAND xcrun --sdk "${RUST_SDK_NAME}" --show-sdk-path
            OUTPUT_VARIABLE RUST_SDKROOT OUTPUT_STRIP_TRAILING_WHITESPACE RESULT_VARIABLE RUST_RESULT)
        if(NOT RUST_RESULT EQUAL 0)
            message(FATAL_ERROR "Cannot resolve the configured macOS SDK")
        endif()
    endif()
    if(NOT IS_DIRECTORY "${RUST_SDKROOT}")
        message(FATAL_ERROR "Configured macOS SDK does not exist: ${RUST_SDKROOT}")
    endif()
    # Both compilers consume the same SDK and deployment minimum.
    set(CMAKE_OSX_SYSROOT "${RUST_SDKROOT}" CACHE PATH "macOS SDK" FORCE)
    list(APPEND RUST_BUILD_ENV "SDKROOT=${RUST_SDKROOT}" "MACOSX_DEPLOYMENT_TARGET=${CMAKE_OSX_DEPLOYMENT_TARGET}")
    string(REPLACE "." ";" RUST_MIN_COMPONENTS "${CMAKE_OSX_DEPLOYMENT_TARGET}")
    list(LENGTH RUST_MIN_COMPONENTS RUST_MIN_COUNT)
    list(GET RUST_MIN_COMPONENTS 0 RUST_MIN_MAJOR)
    set(RUST_MIN_MINOR 0)
    set(RUST_MIN_PATCH 0)
    if(RUST_MIN_COUNT GREATER 1)
        list(GET RUST_MIN_COMPONENTS 1 RUST_MIN_MINOR)
    endif()
    if(RUST_MIN_COUNT GREATER 2)
        list(GET RUST_MIN_COMPONENTS 2 RUST_MIN_PATCH)
    endif()
    math(EXPR RUST_MIN_MACRO "${RUST_MIN_MAJOR} * 10000 + ${RUST_MIN_MINOR} * 100 + ${RUST_MIN_PATCH}")
    set(RUST_ARCH_CHECK "defined(__aarch64__)")
    set(RUST_PLATFORM_CHECK "defined(__APPLE__) && TARGET_OS_OSX && __ENVIRONMENT_MAC_OS_X_VERSION_MIN_REQUIRED__ == ${RUST_MIN_MACRO}")
    set(RUST_CHECK_HEADERS "#include <TargetConditionals.h>")
elseif(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # WindowsRust selected CRT and x64 before target creation; compiler macros
    # below validate that target.
    if(NOT RUST_HOST STREQUAL "x86_64-pc-windows-msvc")
        message(FATAL_ERROR "Windows Rust requires an x86_64 Windows MSVC Rust host; 32-bit Windows is unsupported")
    endif()
    set(RUST_TARGET "${RUST_WINDOWS_TARGET}")
    set(RUST_REQUIRED_POINTER_BYTES 8)
    set(RUST_ARCH_CHECK "${RUST_WINDOWS_ARCH_CHECK}")
    set(RUST_PLATFORM_CHECK "defined(_WIN32) && defined(_MSC_VER) && _MSC_VER >= 1930 && _MSC_VER < 1950")
    set(RUST_CHECK_HEADERS "")
    set(RUST_ARCHIVE_NAME openttd_kernels.lib)
    set(RUST_CRT static-release)
    set(RUST_EFFECTIVE_FLAGS -C target-feature=+crt-static)
    string(TOUPPER "${RUST_TARGET}" RUST_WINDOWS_TARGET_ENV)
    string(REPLACE "-" "_" RUST_WINDOWS_TARGET_ENV "${RUST_WINDOWS_TARGET_ENV}")
    # Keep one known target/CRT configuration; do not silently replace user flags.
    foreach(RUST_CONFLICT CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
            "CARGO_TARGET_${RUST_WINDOWS_TARGET_ENV}_RUSTFLAGS" "CARGO_TARGET_${RUST_WINDOWS_TARGET_ENV}_LINKER")
        if(DEFINED ENV{${RUST_CONFLICT}} AND NOT "$ENV{${RUST_CONFLICT}}" STREQUAL "")
            message(FATAL_ERROR "Windows Rust refuses unvalidated ${RUST_CONFLICT} overrides")
        endif()
    endforeach()
    string(STRIP "$ENV{RUSTFLAGS}" RUST_USER_FLAGS)
    if(RUST_USER_FLAGS AND NOT RUST_USER_FLAGS STREQUAL "-C target-feature=+crt-static" AND
       NOT RUST_USER_FLAGS STREQUAL "-Ctarget-feature=+crt-static")
        message(FATAL_ERROR "Windows Rust requires RUSTFLAGS=-C target-feature=+crt-static; contradictory or unvalidated flags are unsupported")
    endif()
    if(DEFINED ENV{CARGO_PROFILE_RELEASE_PANIC} AND NOT "$ENV{CARGO_PROFILE_RELEASE_PANIC}" STREQUAL "abort")
        message(FATAL_ERROR "Windows Rust requires release panic=abort")
    endif()
    if(DEFINED ENV{CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS} AND NOT "$ENV{CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS}" STREQUAL "true")
        message(FATAL_ERROR "Windows Rust requires release overflow checks")
    endif()
    list(APPEND RUST_BUILD_ENV "RUSTFLAGS=-C target-feature=+crt-static" "--unset=CARGO_ENCODED_RUSTFLAGS")
else()
    message(FATAL_ERROR "The Rust build supports native GNU/Linux, macOS arm64 and validated Windows MSVC only")
endif()
include(CheckCXXSourceCompiles)
unset(RUST_CXX_TARGET_MATCHES CACHE)
check_cxx_source_compiles("${RUST_CHECK_HEADERS}\n#if !(${RUST_ARCH_CHECK} && ${RUST_PLATFORM_CHECK})\n#error Rust/C++ target mismatch\n#endif\nstatic_assert(sizeof(void *) == ${RUST_REQUIRED_POINTER_BYTES});\nint main() { return 0; }" RUST_CXX_TARGET_MATCHES)
if(NOT RUST_CXX_TARGET_MATCHES OR NOT CMAKE_SIZEOF_VOID_P EQUAL RUST_REQUIRED_POINTER_BYTES)
    message(FATAL_ERROR "Configured C++ architecture/platform/pointer width does not match Rust target ${RUST_TARGET} (host ${RUST_HOST})")
endif()
set(RUST_TARGET "${RUST_TARGET}" CACHE INTERNAL "Validated native Rust target" FORCE)
set(RUST_TARGET_DIR "${CMAKE_BINARY_DIR}/cargo" CACHE INTERNAL "Cargo artifacts" FORCE)
set(RUST_ARCHIVE "${RUST_TARGET_DIR}/${RUST_TARGET}/release/${RUST_ARCHIVE_NAME}" CACHE INTERNAL "Shared Rust archive" FORCE)
set(RUST_HOST "${RUST_HOST}" CACHE INTERNAL "Pinned Rust compiler host" FORCE)
set(RUST_CRT "${RUST_CRT}" CACHE INTERNAL "Validated native CRT policy" FORCE)
set(RUST_EFFECTIVE_FLAGS "${RUST_EFFECTIVE_FLAGS}" CACHE INTERNAL "Direct rustc and Cargo target flags" FORCE)
set(RUST_PLATFORM "${CMAKE_SYSTEM_NAME}" CACHE INTERNAL "Validated C++ platform" FORCE)
set(RUST_POINTER_WIDTH "${CMAKE_SIZEOF_VOID_P}" CACHE INTERNAL "Validated C++ pointer bytes" FORCE)
file(WRITE "${CMAKE_BINARY_DIR}/rust-toolchain.txt" "${RUST_VERSION}\ntarget=${RUST_TARGET}\ncrt=${RUST_CRT}\nflags=${RUST_EFFECTIVE_FLAGS}\narchitecture=${CMAKE_OSX_ARCHITECTURES}\npointer_bytes=${RUST_POINTER_WIDTH}\nsdk=${RUST_SDKROOT}\ndeployment_target=${CMAKE_OSX_DEPLOYMENT_TARGET}\n")
# Makefiles do not track command-line/environment changes as output dependencies.
# Generate a content-stable configuration file and invalidate the release crate
# only when its effective configuration changes, including SDK-only changes.
set(RUST_CONFIGURATION "compiler=${RUSTC_EXECUTABLE}\ncargo=${CARGO_EXECUTABLE}\n${RUST_VERSION}target=${RUST_TARGET}\ncrt=${RUST_CRT}\nflags=${RUST_EFFECTIVE_FLAGS}\nsdk=${RUST_SDKROOT}\ndeployment=${CMAKE_OSX_DEPLOYMENT_TARGET}\n")
# Native _DEBUG is a build-time choice in Rust too: Debug selects the original
# TileAdd's coordinate reconstruction and assertions (map.cpp). services_ffi.h
# rejects a translation unit whose _DEBUG differs from the archive's feature.
set(RUST_FEATURES "")
if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    list(APPEND RUST_FEATURES "native-debug")
    add_compile_definitions(OPENTTD_RUST_NATIVE_DEBUG)
endif()
# So is the game's assert policy (!NDEBUG || WITH_ASSERT, from OPTION_USE_ASSERTS):
# native_assert! evaluates its predicate only under native-assert. services.cpp
# rejects a game whose policy differs from the archive's feature.
if(OPTION_USE_ASSERTS)
    list(APPEND RUST_FEATURES "native-assert")
    add_compile_definitions(OPENTTD_RUST_NATIVE_ASSERT)
endif()
string(REPLACE ";" "," RUST_FEATURES "${RUST_FEATURES}")
if(RUST_FEATURES)
    string(APPEND RUST_CONFIGURATION "features=${RUST_FEATURES}\n")
endif()
string(TOUPPER "${RUST_TARGET}" RUST_TARGET_ENV)
string(REPLACE "-" "_" RUST_TARGET_ENV "${RUST_TARGET_ENV}")
set(RUST_CONFIGURATION_ENV RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTC_WRAPPER
    RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_RUSTFLAGS
    "CARGO_TARGET_${RUST_TARGET_ENV}_RUSTFLAGS" "CARGO_TARGET_${RUST_TARGET_ENV}_LINKER"
    CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_DEBUG
    CARGO_PROFILE_RELEASE_STRIP CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS
    CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS CARGO_PROFILE_RELEASE_LTO
    CARGO_PROFILE_RELEASE_PANIC CARGO_PROFILE_RELEASE_INCREMENTAL
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS)
foreach(RUST_ENV IN LISTS RUST_CONFIGURATION_ENV)
    if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND RUST_ENV STREQUAL "RUSTFLAGS")
        string(APPEND RUST_CONFIGURATION "RUSTFLAGS=-C target-feature=+crt-static\n")
        continue()
    endif()
    if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND RUST_ENV STREQUAL "CARGO_ENCODED_RUSTFLAGS")
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=<unset>\n")
        list(APPEND RUST_BUILD_ENV "--unset=${RUST_ENV}")
        continue()
    endif()
    if(DEFINED ENV{${RUST_ENV}})
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=$ENV{${RUST_ENV}}\n")
        list(APPEND RUST_BUILD_ENV "${RUST_ENV}=$ENV{${RUST_ENV}}")
    else()
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=<unset>\n")
        list(APPEND RUST_BUILD_ENV "--unset=${RUST_ENV}")
    endif()
endforeach()
set(RUST_PREVIOUS_CONFIGURATION "")
if(EXISTS "${CMAKE_BINARY_DIR}/rust-build-configuration.txt")
    file(READ "${CMAKE_BINARY_DIR}/rust-build-configuration.txt" RUST_PREVIOUS_CONFIGURATION)
endif()
if(NOT RUST_CONFIGURATION STREQUAL RUST_PREVIOUS_CONFIGURATION)
    file(WRITE "${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "${RUST_CONFIGURATION}")
endif()
file(GLOB_RECURSE RUST_MANIFEST_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/Cargo.toml")
file(GLOB RUST_BUILD_SCRIPT_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/build.rs")
file(GLOB_RECURSE RUST_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*.rs" "${CMAKE_SOURCE_DIR}/rust/*/Cargo.toml")
# openttd-kernels' build script derives table::strings from the master language file.
set(RUST_MASTER_LANG_FILE "${CMAKE_SOURCE_DIR}/src/lang/english.txt")
# Track only manifest/toolchain/build-script files as configure dependencies; content edits
# to .rs files trigger the build-time custom commands without a full CMake reconfigure.
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${RUST_MANIFEST_INPUTS} ${RUST_BUILD_SCRIPT_INPUTS}
    "${RUST_MASTER_LANG_FILE}" "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake")
# Each archive command copies the table::strings source it compiled here, for the string-ID check.
set(RUST_TABLE_STRINGS "${CMAKE_BINARY_DIR}/rust-table-strings.rs")
set(RUST_NATIVE_LIBS_LOG "${CMAKE_BINARY_DIR}/rust-native-libs.log")
set(RUST_NATIVE_LIBS_DIGEST_FILE "${CMAKE_BINARY_DIR}/rust-native-libs.digest")
set(RUST_NATIVE_LIBS_INPUTS
    "${CMAKE_BINARY_DIR}/rust-build-configuration.txt"
    "${CMAKE_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_SOURCE_DIR}/rust-toolchain.toml"
    "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
    ${RUST_MANIFEST_INPUTS}
    ${RUST_BUILD_SCRIPT_INPUTS})
list(SORT RUST_NATIVE_LIBS_INPUTS)
set(RUST_NATIVE_LIBS_DIGEST_TEXT "")
foreach(RUST_DIGEST_INPUT IN LISTS RUST_NATIVE_LIBS_INPUTS)
    file(SHA256 "${RUST_DIGEST_INPUT}" RUST_INPUT_HASH)
    string(APPEND RUST_NATIVE_LIBS_DIGEST_TEXT "${RUST_DIGEST_INPUT}=${RUST_INPUT_HASH}\n")
endforeach()
string(SHA256 RUST_NATIVE_LIBS_DIGEST "${RUST_NATIVE_LIBS_DIGEST_TEXT}")
set(RUST_PREVIOUS_NATIVE_LIBS_DIGEST "")
if(EXISTS "${RUST_NATIVE_LIBS_DIGEST_FILE}")
    file(READ "${RUST_NATIVE_LIBS_DIGEST_FILE}" RUST_PREVIOUS_NATIVE_LIBS_DIGEST)
endif()
if(NOT EXISTS "${RUST_NATIVE_LIBS_LOG}" OR NOT RUST_NATIVE_LIBS_DIGEST STREQUAL RUST_PREVIOUS_NATIVE_LIBS_DIGEST)
    # Build the real crate once so dependency-added native libraries participate in linkage.
    execute_process(COMMAND "${CMAKE_COMMAND}" -E env ${RUST_BUILD_ENV} "${CMAKE_COMMAND}"
        "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
        "-DLOG=${CMAKE_BINARY_DIR}/rust-build.log" "-DTABLE_STRINGS=${RUST_TABLE_STRINGS}"
        "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "-DFEATURES=${RUST_FEATURES}"
        -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}" RESULT_VARIABLE RUST_RESULT)
    if(NOT RUST_RESULT EQUAL 0)
        message(FATAL_ERROR "Cannot obtain native static libraries for ${RUST_TARGET}; see rust-build.log")
    endif()
    file(READ "${CMAKE_BINARY_DIR}/rust-build.log" RUST_LIB_OUTPUT)
    file(WRITE "${RUST_NATIVE_LIBS_LOG}" "${RUST_LIB_OUTPUT}")
    file(WRITE "${RUST_NATIVE_LIBS_DIGEST_FILE}" "${RUST_NATIVE_LIBS_DIGEST}")
else()
    file(READ "${RUST_NATIVE_LIBS_LOG}" RUST_LIB_OUTPUT)
endif()
string(REGEX MATCH "native-static-libs:([^\r\n]*)" RUST_NATIVE_LINE "${RUST_LIB_OUTPUT}")
string(STRIP "${CMAKE_MATCH_1}" CMAKE_MATCH_1)
# The wasm32-unknown-emscripten standard library needs nothing beyond emcc's default libraries.
if(NOT RUST_NATIVE_LINE OR (NOT CMAKE_MATCH_1 AND NOT EMSCRIPTEN))
    message(FATAL_ERROR "Cannot obtain native static libraries for ${RUST_TARGET}; see rust-native-libs.log")
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    separate_arguments(RUST_NATIVE_LIBS WINDOWS_COMMAND "${CMAKE_MATCH_1}")
else()
    separate_arguments(RUST_NATIVE_LIBS UNIX_COMMAND "${CMAKE_MATCH_1}")
endif()
set(RUST_NATIVE_LIBS "${RUST_NATIVE_LIBS}" CACHE INTERNAL "Pinned Rust native link flags" FORCE)
add_custom_command(OUTPUT "${RUST_ARCHIVE}" "${RUST_TABLE_STRINGS}"
    COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "${CMAKE_COMMAND}"
        "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
        "-DLOG=${CMAKE_BINARY_DIR}/rust-build.log" "-DTABLE_STRINGS=${RUST_TABLE_STRINGS}"
        "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "-DFEATURES=${RUST_FEATURES}"
        -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS ${RUST_INPUTS} "${RUST_MASTER_LANG_FILE}" "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
        "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
        "${CMAKE_BINARY_DIR}/rust-build-configuration.txt"
    COMMENT "Building shared Rust algorithms for ${RUST_TARGET}" VERBATIM)
add_custom_target(openttd_rust_build DEPENDS "${RUST_ARCHIVE}")
add_library(openttd_rust STATIC IMPORTED)
set_target_properties(openttd_rust PROPERTIES IMPORTED_LOCATION "${RUST_ARCHIVE}")
add_dependencies(openttd_rust openttd_rust_build)
if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # rustc includes /defaultlib:libcmt among native dependencies. A slash-prefixed
    # token is a linker option, not an absolute file dependency. Keep the complete
    # Windows-decoded argument sequence in one SHELL group to retain duplicates
    # and order; quote each argument for CMake's UNIX_COMMAND SHELL parser only.
    set(RUST_NATIVE_OPTIONS "")
    foreach(RUST_LIB IN LISTS RUST_NATIVE_LIBS)
        string(REPLACE "'" "'\\''" RUST_QUOTED_LIB "${RUST_LIB}")
        string(APPEND RUST_NATIVE_OPTIONS " '${RUST_QUOTED_LIB}'")
    endforeach()
    target_link_options(openttd_rust INTERFACE "SHELL:${RUST_NATIVE_OPTIONS}")
else()
    # Keep framework pairs intact if a future pinned standard library requires them.
    set(RUST_FRAMEWORK_NEXT FALSE)
    foreach(RUST_LIB IN LISTS RUST_NATIVE_LIBS)
        if(RUST_FRAMEWORK_NEXT)
            target_link_options(openttd_rust INTERFACE "SHELL:-framework ${RUST_LIB}")
            set(RUST_FRAMEWORK_NEXT FALSE)
        elseif(RUST_LIB STREQUAL "-framework")
            set(RUST_FRAMEWORK_NEXT TRUE)
        else()
            target_link_libraries(openttd_rust INTERFACE "${RUST_LIB}")
        endif()
    endforeach()
    if(RUST_FRAMEWORK_NEXT)
        message(FATAL_ERROR "Incomplete Rust framework link flag")
    endif()
endif()
target_compile_definitions(openttd_rust INTERFACE WITH_RUST)

if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # Public symbols in actual MSVC linker maps establish archive linkage.
    target_link_options(openttd_rust INTERFACE "/MAP:${CMAKE_BINARY_DIR}/$<TARGET_PROPERTY:NAME>.map")
endif()

# Native oracles add code only; each executable links exactly one Rust archive.
if(NOT OPTION_TOOLS_ONLY)
    set(RUST_TEST_TARGET_DIR "${CMAKE_BINARY_DIR}/cargo-native-test-support")
    set(RUST_TEST_ARCHIVE "${RUST_TEST_TARGET_DIR}/${RUST_TARGET}/release/${RUST_ARCHIVE_NAME}")
    set(RUST_TEST_FEATURES "native-test-support")
    if(RUST_FEATURES)
        string(APPEND RUST_TEST_FEATURES ",${RUST_FEATURES}")
    endif()
    file(GENERATE OUTPUT "${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
        CONTENT "${RUST_CONFIGURATION}features=${RUST_TEST_FEATURES}\n")
    set(RUST_TEST_TABLE_STRINGS "${CMAKE_BINARY_DIR}/rust-native-test-table-strings.rs")
    add_custom_command(OUTPUT "${RUST_TEST_ARCHIVE}" "${RUST_TEST_TABLE_STRINGS}"
        COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "CARGO_TARGET_DIR=${RUST_TEST_TARGET_DIR}" "${CMAKE_COMMAND}"
            "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
            "-DFEATURES=${RUST_TEST_FEATURES}" "-DLOG=${CMAKE_BINARY_DIR}/rust-native-test-build.log"
            "-DTABLE_STRINGS=${RUST_TEST_TABLE_STRINGS}"
            "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
            -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        DEPENDS ${RUST_INPUTS} "${RUST_MASTER_LANG_FILE}" "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
            "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
            "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
            "${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
        COMMENT "Building native-test Rust support for ${RUST_TARGET}" VERBATIM)
    add_custom_target(openttd_rust_native_test_support_build DEPENDS "${RUST_TEST_ARCHIVE}")
    add_library(openttd_rust_native_test_support STATIC IMPORTED)
    set_target_properties(openttd_rust_native_test_support PROPERTIES IMPORTED_LOCATION "${RUST_TEST_ARCHIVE}")
    add_dependencies(openttd_rust_native_test_support openttd_rust_native_test_support_build)
    foreach(RUST_PROPERTY INTERFACE_COMPILE_DEFINITIONS INTERFACE_LINK_LIBRARIES INTERFACE_LINK_OPTIONS)
        get_target_property(RUST_VALUE openttd_rust ${RUST_PROPERTY})
        if(RUST_VALUE)
            set_property(TARGET openttd_rust_native_test_support PROPERTY ${RUST_PROPERTY} "${RUST_VALUE}")
        endif()
    endforeach()
endif()

# Hold the table::strings each Rust archive compiled, which its build script derives from the
# master language file, to the table/strings.h strgen writes from it. The check builds on the host
# in its own target directory. The game waits on openttd_rust_strings_check and native test
# executables wait on openttd_rust_native_test_strings_check so building one never forces the other
# archive to compile; strgen and settingsgen, which link the archive but no string ID, wait on
# neither.
if(NOT OPTION_TOOLS_ONLY)
    file(GLOB_RECURSE RUST_STRGEN_INPUTS CONFIGURE_DEPENDS
        "${CMAKE_SOURCE_DIR}/rust/openttd-strgen/src/*.rs"
        "${CMAKE_SOURCE_DIR}/rust/openttd-strgen/Cargo.toml"
        "${CMAKE_SOURCE_DIR}/rust/openttd-core/src/*.rs"
        "${CMAKE_SOURCE_DIR}/rust/openttd-core/Cargo.toml")
    set(RUST_STRINGS_CHECK_STAMP "${CMAKE_BINARY_DIR}/rust-strings-check.stamp")
    add_custom_command(OUTPUT "${RUST_STRINGS_CHECK_STAMP}"
        COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "CARGO_TARGET_DIR=${CMAKE_BINARY_DIR}/cargo-strgen"
            "${CARGO_EXECUTABLE}" run --quiet --release --locked --package openttd-strgen --target "${RUST_HOST}"
            --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml" --
            "${CMAKE_BINARY_DIR}/generated/table/strings.h" "${RUST_TABLE_STRINGS}"
        COMMAND ${CMAKE_COMMAND} -E touch "${RUST_STRINGS_CHECK_STAMP}"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        DEPENDS table_strings "${CMAKE_BINARY_DIR}/generated/table/strings.h"
            "${RUST_ARCHIVE}" "${RUST_TABLE_STRINGS}"
            ${RUST_STRGEN_INPUTS} "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
            "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
        COMMENT "Checking Rust string IDs against table/strings.h" VERBATIM)
    add_custom_target(openttd_rust_strings_check DEPENDS "${RUST_STRINGS_CHECK_STAMP}")
    # The copy has one producer: its archive target runs first.
    add_dependencies(openttd_rust_strings_check openttd_rust_build)

    set(RUST_TEST_STRINGS_CHECK_STAMP "${CMAKE_BINARY_DIR}/rust-native-test-strings-check.stamp")
    add_custom_command(OUTPUT "${RUST_TEST_STRINGS_CHECK_STAMP}"
        COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "CARGO_TARGET_DIR=${CMAKE_BINARY_DIR}/cargo-strgen"
            "${CARGO_EXECUTABLE}" run --quiet --release --locked --package openttd-strgen --target "${RUST_HOST}"
            --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml" --
            "${CMAKE_BINARY_DIR}/generated/table/strings.h" "${RUST_TEST_TABLE_STRINGS}"
        COMMAND ${CMAKE_COMMAND} -E touch "${RUST_TEST_STRINGS_CHECK_STAMP}"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        DEPENDS table_strings "${CMAKE_BINARY_DIR}/generated/table/strings.h"
            "${RUST_TEST_ARCHIVE}" "${RUST_TEST_TABLE_STRINGS}"
            ${RUST_STRGEN_INPUTS} "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
            "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
        COMMENT "Checking native-test Rust string IDs against table/strings.h" VERBATIM)
    add_custom_target(openttd_rust_native_test_strings_check DEPENDS "${RUST_TEST_STRINGS_CHECK_STAMP}")
    # The copy has one producer: its archive target runs first.
    add_dependencies(openttd_rust_native_test_strings_check openttd_rust_native_test_support_build)
endif()

# Derive native ABI checks from the same declarations compiled by Rust.
# Generate once at configure time when missing (so post-configure tools and the output list see
# generated-abi/), then keep fragments updated at build time without reconfiguring on .rs edits.
# A content-stable filename manifest triggers a reconfigure only when the set of abi-* files changes.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
set(RUST_ABI_DIR "${CMAKE_BINARY_DIR}/generated-abi")
set(RUST_ABI_STAMP "${CMAKE_BINARY_DIR}/generated-abi.stamp")
set(RUST_ABI_MANIFEST "${CMAKE_BINARY_DIR}/generated-abi.manifest")
file(GLOB_RECURSE RUST_ABI_SRC_HEADERS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/*.h" "${CMAKE_SOURCE_DIR}/src/*.hpp")
file(GLOB_RECURSE RUST_ABI_TEST_HEADERS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/tests/*.h" "${CMAKE_SOURCE_DIR}/src/tests/*.hpp")
if(RUST_ABI_TEST_HEADERS)
    list(REMOVE_ITEM RUST_ABI_SRC_HEADERS ${RUST_ABI_TEST_HEADERS})
endif()
file(GLOB_RECURSE RUST_ABI_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/src/*.rs" "${CMAKE_SOURCE_DIR}/src/rust/*.h*" "${CMAKE_SOURCE_DIR}/tools/migration/windows-abi/*.inc")
list(APPEND RUST_ABI_INPUTS ${RUST_ABI_SRC_HEADERS})
list(REMOVE_DUPLICATES RUST_ABI_INPUTS)
if(NOT IS_DIRECTORY "${RUST_ABI_DIR}" OR NOT EXISTS "${RUST_ABI_STAMP}" OR NOT EXISTS "${RUST_ABI_MANIFEST}")
    execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${RUST_ABI_DIR}"
        RESULT_VARIABLE RUST_ABI_RESULT)
    if(NOT RUST_ABI_RESULT EQUAL 0)
        message(FATAL_ERROR "Rust ABI generation failed")
    endif()
    file(GLOB RUST_ABI_INIT_OUTPUTS "${RUST_ABI_DIR}/abi-*")
    set(RUST_ABI_INIT_NAMES "")
    foreach(RUST_ABI_OUTPUT IN LISTS RUST_ABI_INIT_OUTPUTS)
        get_filename_component(RUST_ABI_NAME "${RUST_ABI_OUTPUT}" NAME)
        list(APPEND RUST_ABI_INIT_NAMES "${RUST_ABI_NAME}")
    endforeach()
    list(SORT RUST_ABI_INIT_NAMES)
    string(REPLACE ";" "\n" RUST_ABI_MANIFEST_TEXT "${RUST_ABI_INIT_NAMES}")
    if(RUST_ABI_MANIFEST_TEXT)
        string(APPEND RUST_ABI_MANIFEST_TEXT "\n")
    endif()
    file(WRITE "${RUST_ABI_MANIFEST}" "${RUST_ABI_MANIFEST_TEXT}")
    file(TOUCH "${RUST_ABI_STAMP}")
endif()
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${RUST_ABI_MANIFEST}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py")
file(GLOB RUST_ABI_OUTPUTS "${RUST_ABI_DIR}/abi-*")
add_custom_command(OUTPUT "${RUST_ABI_STAMP}" ${RUST_ABI_OUTPUTS}
    COMMAND "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${RUST_ABI_DIR}"
    COMMAND "${Python3_EXECUTABLE}" -c
        "import pathlib,sys; d,m=pathlib.Path(sys.argv[1]),pathlib.Path(sys.argv[2]); t='\\n'.join(sorted(p.name for p in d.glob('abi-*') if p.is_file()))+'\\n'; (m.exists() and m.read_text(encoding='utf-8')==t) or m.write_text(t,encoding='utf-8')"
        "${RUST_ABI_DIR}" "${RUST_ABI_MANIFEST}"
    COMMAND "${CMAKE_COMMAND}" -E touch "${RUST_ABI_STAMP}"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS ${RUST_ABI_INPUTS} "${CMAKE_SOURCE_DIR}/tools/generate-abi.py"
    COMMENT "Generating Rust ABI headers" VERBATIM)
add_custom_target(openttd_rust_abi_gen DEPENDS "${RUST_ABI_STAMP}")
include_directories("${RUST_ABI_DIR}" "${CMAKE_SOURCE_DIR}/src/rust")
