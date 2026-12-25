cmake_minimum_required(VERSION 3.16)

if (NOT HOST_BINARY_DIR)
    # strgen is a Rust program without C++. Cargo builds it for the host in a target directory of
    # its own, so that the Rust archive's crates do not rebuild it, and every language with it.
    set(STRGEN_TARGET_DIR "${CMAKE_BINARY_DIR}/cargo-strgen")
    set(STRGEN_EXECUTABLE "${CMAKE_CURRENT_BINARY_DIR}/strgen${CMAKE_EXECUTABLE_SUFFIX}")
    file(GLOB_RECURSE STRGEN_INPUTS CONFIGURE_DEPENDS
            "${CMAKE_SOURCE_DIR}/rust/openttd-strgen/src/*.rs"
            "${CMAKE_SOURCE_DIR}/rust/openttd-core/src/*.rs"
    )
    # A plain copy: the executable must become newer than its inputs.
    add_custom_command(OUTPUT "${STRGEN_EXECUTABLE}"
            COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "CARGO_TARGET_DIR=${STRGEN_TARGET_DIR}"
                    "${CARGO_EXECUTABLE}" build --quiet --release --locked --package openttd-strgen --bin strgen
                    --target "${RUST_HOST}" --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml"
            COMMAND ${CMAKE_COMMAND} -E copy
                    "${STRGEN_TARGET_DIR}/${RUST_HOST}/release/strgen${CMAKE_EXECUTABLE_SUFFIX}" "${STRGEN_EXECUTABLE}"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
            DEPENDS ${STRGEN_INPUTS}
                    "${CMAKE_SOURCE_DIR}/rust/openttd-strgen/Cargo.toml"
                    "${CMAKE_SOURCE_DIR}/rust/openttd-core/Cargo.toml"
                    "${CMAKE_SOURCE_DIR}/Cargo.toml"
                    "${CMAKE_SOURCE_DIR}/Cargo.lock"
                    "${CMAKE_SOURCE_DIR}/rust-toolchain.toml"
                    "${CMAKE_BINARY_DIR}/rust-build-configuration.txt"
            COMMENT "Building strgen"
            VERBATIM
    )
    # ALL: an imported executable is in no default build, but a tools-only tree builds only that.
    # SOURCES: DEPENDS would take the name of the file for the target strgen below.
    add_custom_target(strgen_build ALL SOURCES "${STRGEN_EXECUTABLE}")

    # GLOBAL: src/lang runs it.
    add_executable(strgen IMPORTED GLOBAL)
    set_target_properties(strgen PROPERTIES IMPORTED_LOCATION "${STRGEN_EXECUTABLE}")
    add_dependencies(strgen strgen_build)

    # What export(TARGETS), which takes no imported target, would write for HOST_BINARY_DIR.
    file(WRITE "${CMAKE_BINARY_DIR}/strgen.cmake"
            "add_executable(strgen IMPORTED)\nset_target_properties(strgen PROPERTIES IMPORTED_LOCATION \"${STRGEN_EXECUTABLE}\")\n")
    add_dependencies(tools strgen_build)
endif()

if(OPTION_TOOLS_ONLY)
    return()
endif()

# Source Files
add_files(strgen_base.cpp)

# Header Files
add_files(strgen.h)
