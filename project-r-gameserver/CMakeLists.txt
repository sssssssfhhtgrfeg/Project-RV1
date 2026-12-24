cmake_minimum_required(VERSION 3.20)
project(ProjectRGameServer LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(MSVC)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
    add_compile_options(/utf-8 /W4 /WX)
    add_compile_definitions(WIN32_LEAN_AND_MEAN NOMINMAX PROJECTR_GS_EXPORTS _WINDOWS _USRDLL)
endif()

add_library(ProjectR_GS SHARED
    dllmain.cpp
    anticheat.cpp
    ue_reflection.cpp
    version_pack.cpp
    playlist_registry.cpp
    gamemodes.cpp
    fncs.cpp
    rewards.cpp
    mcp_loadout_applier.cpp
    bots.cpp
    npcs.cpp
    stw.cpp
    creative.cpp
    metaverse.cpp
    gameplay_modern.cpp
    gameserver_net.cpp
    replays.cpp
    hardware_scaler.cpp
    events.cpp
    crash_handler.cpp
    e2e_test.cpp
    auto_update_manifest.cpp
    sandbox.cpp
    src/stw/StwCampaignManager.cpp
    src/gameplay/ModernMechanics.cpp
    src/rpc/ProcessEventRpcBindings.cpp
    src/sprites/SpriteSystem.cpp
    src/stw/StwCampaignManager.h
    src/sprites/SpriteSystem.hpp
    src/security/SafetyHooks.hpp
    mcp_loadout_applier.h
    src/gameplay/ModernMechanics.h
    src/rpc/ProcessEventRpcBindings.h
    src/eras/era_versions.hpp
)

target_include_directories(ProjectR_GS PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}
    ${CMAKE_CURRENT_SOURCE_DIR}/src
    ${CMAKE_CURRENT_SOURCE_DIR}/src/stw
    ${CMAKE_CURRENT_SOURCE_DIR}/src/gameplay
    ${CMAKE_CURRENT_SOURCE_DIR}/src/rpc
    ${CMAKE_CURRENT_SOURCE_DIR}/src/sprites
    ${CMAKE_CURRENT_SOURCE_DIR}/src/security
    ${CMAKE_CURRENT_SOURCE_DIR}/src/reflection
)

if(WIN32)
    target_link_libraries(ProjectR_GS PRIVATE winhttp ws2_32)
endif()

if(BUILD_TESTING)
    enable_testing()
    add_executable(sprite_system_test tests/sprite_system_test.cpp src/sprites/SpriteSystem.cpp)
    target_include_directories(sprite_system_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
    add_test(NAME sprite_system_test COMMAND sprite_system_test)
    add_executable(safety_hooks_test tests/safety_hooks_test.cpp)
    target_include_directories(safety_hooks_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src ${CMAKE_CURRENT_SOURCE_DIR}/include)
    add_test(NAME safety_hooks_test COMMAND safety_hooks_test)
    add_executable(anticheat_test tests/anticheat_test.cpp anticheat.cpp)
    target_include_directories(anticheat_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
    if(NOT WIN32)
        target_include_directories(anticheat_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/tests/windows_stub)
        target_compile_definitions(anticheat_test PRIVATE PROJECTR_SYNTAX_CHECK)
    endif()
    add_test(NAME anticheat_test COMMAND anticheat_test)
endif()
