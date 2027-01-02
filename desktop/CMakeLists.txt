cmake_minimum_required(VERSION 3.21)

file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/../VERSION" FLOW_VERSION LIMIT_COUNT 1)
project(flow-desktop VERSION ${FLOW_VERSION} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

# Warnings are errors: a codebase that learns to ignore its warnings never unlearns it.
add_compile_options(-Wall -Wextra -Wpedantic -Werror)

# 6.4 is Ubuntu 24.04's, the oldest the release supports.
find_package(Qt6 6.4 REQUIRED COMPONENTS Core DBus Gui Network OpenGL QmlIntegration Quick Test)
find_package(PkgConfig REQUIRED)
# What ships carries its own mpv, made by tools/build_mpv.sh; a developer may keep the system's.
set(FLOW_MPV_PREFIX "" CACHE PATH "Where tools/build_mpv.sh put libmpv; empty for the system's")
if(FLOW_MPV_PREFIX)
    set(ENV{PKG_CONFIG_PATH} "${FLOW_MPV_PREFIX}/lib/pkgconfig:$ENV{PKG_CONFIG_PATH}")
endif()
# Asked anew each time: a build folder would keep the answer given before FLOW_MPV_PREFIX
# was set, or unset.
unset(__pkg_config_checked_mpv CACHE)
unset(pkgcfg_lib_mpv_mpv CACHE)
pkg_check_modules(mpv REQUIRED IMPORTED_TARGET mpv)
# A wrong folder would otherwise be answered by the system's mpv, without a word.
if(FLOW_MPV_PREFIX)
    # As real paths: the folder may be named through a link, or with a trailing slash.
    file(REAL_PATH "${mpv_LIBDIR}" found)
    file(REAL_PATH "${FLOW_MPV_PREFIX}/lib" wanted)
    if(NOT found STREQUAL wanted)
        message(FATAL_ERROR "no libmpv in ${FLOW_MPV_PREFIX}: pkg-config found ${mpv_LIBDIR}")
    endif()
endif()

set(qml_files qml/Main.qml qml/AboutPage.qml qml/CategoryPage.qml qml/CorrectTitle.qml qml/FilmPage.qml qml/Header.qml qml/Hero.qml qml/HomePage.qml
    qml/Message.qml qml/Notice.qml qml/PageStack.qml qml/PlayerScreen.qml qml/PosterGrid.qml qml/Search.qml qml/SearchPage.qml qml/SeriesPage.qml qml/TextButton.qml qml/Theme.qml
    qml/Words.qml qml/WorkPage.qml qml/WorkPoster.qml
    qml/parts/Backdrop.qml qml/parts/Card.qml qml/parts/CardGrid.qml qml/parts/CastRail.qml qml/parts/Choice.qml qml/parts/Cross.qml qml/parts/FocusRing.qml qml/parts/Heading.qml
    qml/parts/Icon.qml qml/parts/IconButton.qml
    qml/parts/Logo.qml qml/parts/Mention.qml qml/parts/PageView.qml qml/parts/Picture.qml qml/parts/PillButton.qml qml/parts/Poster.qml
    qml/parts/Pressable.qml qml/parts/ProgressLine.qml qml/parts/Rail.qml qml/parts/SearchBox.qml qml/parts/SearchField.qml qml/parts/Tab.qml qml/parts/WideCard.qml)
set_source_files_properties(qml/Theme.qml qml/Words.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
set(fonts fonts/BarlowCondensed-Bold.ttf fonts/Inter.ttf fonts/MaterialIconsRound-Regular.otf)
set(mark ../assets/logos/flow-mark-dark.svg)
set_source_files_properties(${mark} PROPERTIES QT_RESOURCE_ALIAS flow-mark.svg)
# As TMDB gives it, from its attribution page: not to be changed.
set(tmdb logos/tmdb.svg)
set_source_files_properties(${tmdb} PROPERTIES QT_RESOURCE_ALIAS tmdb.svg)
# The prefix is said, and the files aliased: the default moved between Qt 6.4 and 6.5.
foreach(file IN LISTS qml_files)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()

# The whole application around a main() of its own: the one that ships, and the one of its tests.
function(add_application target main)
    qt_add_executable(${target} ${main} src/awake.cpp src/catalogue.cpp
        src/correction.cpp src/images.cpp src/pages.cpp src/player.cpp src/server.cpp src/videoitem.cpp)
    target_include_directories(${target} PRIVATE src)
    # One folder per application: two modules of the same name cannot share it.
    set(imports ${CMAKE_CURRENT_BINARY_DIR}/${target}-qml)
    qt_add_qml_module(${target}
        URI Flow
        VERSION 1.0
        RESOURCE_PREFIX /qt/qml
        OUTPUT_DIRECTORY ${imports}/Flow
        IMPORT_PATH ${imports}
        # VideoItem is a QtQuick item: the qmllint of Qt 6.4 is told where its base comes from.
        DEPENDENCIES QtQuick
        # Plugins are loaded at run time from the system, none is linked in.
        NO_IMPORT_SCAN
        QML_FILES ${qml_files}
        RESOURCES ${fonts} ${mark} ${tmdb})
    target_link_libraries(${target} PRIVATE Qt6::Core Qt6::DBus Qt6::Gui Qt6::Network
        Qt6::OpenGL
        Qt6::Quick PkgConfig::mpv)
endfunction()

add_application(flow-desktop src/main.cpp)
target_compile_definitions(flow-desktop PRIVATE FLOW_VERSION="${PROJECT_VERSION}")

include(GNUInstallDirs)
install(TARGETS flow-desktop RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
if(FLOW_MPV_PREFIX)
    # A folder of Flow's own, which the installed program is told to read before the system's.
    set_target_properties(flow-desktop PROPERTIES INSTALL_RPATH "$ORIGIN/../lib/flow")
    file(REAL_PATH "${FLOW_MPV_PREFIX}/lib/libmpv.so.2" libmpv)
    install(FILES ${libmpv} DESTINATION lib/flow RENAME libmpv.so.2)
endif()
install(FILES ../packaging/flow.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES ../assets/logos/flow-mark-dark.svg RENAME flow.svg
    DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps)

enable_testing()
qt_add_executable(player-test tests/player_test.cpp src/player.cpp)
target_include_directories(player-test PRIVATE src)
target_link_libraries(player-test PRIVATE Qt6::Network Qt6::QmlIntegration Qt6::Test PkgConfig::mpv)
add_test(NAME plays COMMAND player-test)
qt_add_executable(videoitem-test tests/videoitem_test.cpp src/player.cpp src/videoitem.cpp)
target_include_directories(videoitem-test PRIVATE src)
target_link_libraries(videoitem-test PRIVATE Qt6::Quick Qt6::OpenGL Qt6::Test PkgConfig::mpv)
add_test(NAME draws COMMAND videoitem-test)
qt_add_executable(catalogue-test tests/catalogue_test.cpp src/catalogue.cpp src/server.cpp)
target_include_directories(catalogue-test PRIVATE src)
target_link_libraries(catalogue-test PRIVATE Qt6::Network Qt6::QmlIntegration Qt6::Test)
add_test(NAME lists COMMAND catalogue-test)
qt_add_executable(pages-test tests/pages_test.cpp src/correction.cpp src/images.cpp src/pages.cpp src/server.cpp)
target_include_directories(pages-test PRIVATE src)
target_link_libraries(pages-test PRIVATE Qt6::Quick Qt6::Test)
add_test(NAME asks COMMAND pages-test)
qt_add_executable(awake-test tests/awake_test.cpp src/awake.cpp)
target_include_directories(awake-test PRIVATE src)
target_link_libraries(awake-test PRIVATE Qt6::DBus Qt6::QmlIntegration Qt6::Test)
# A bus of its own: the test plays the desktop's part, which a real session already holds.
find_program(DBUS_RUN_SESSION dbus-run-session REQUIRED)
add_test(NAME stays-awake COMMAND ${DBUS_RUN_SESSION} -- $<TARGET_FILE:awake-test>)
add_application(screens-test tests/screens_test.cpp)
target_link_libraries(screens-test PRIVATE Qt6::Test)
add_test(NAME shows COMMAND screens-test)
add_application(parts-test tests/parts_test.cpp)
target_link_libraries(parts-test PRIVATE Qt6::Test)
add_test(NAME parts COMMAND parts-test)
# Run side by side on one display, their windows would take the keyboard from each other.
set_tests_properties(draws shows parts PROPERTIES RESOURCE_LOCK screen)
add_test(NAME reports-version COMMAND flow-desktop --version)
set_tests_properties(reports-version PROPERTIES PASS_REGULAR_EXPRESSION "^flow-desktop ${PROJECT_VERSION}")
add_test(NAME checks-startup COMMAND flow-desktop --check-startup)
set_tests_properties(checks-startup PROPERTIES ENVIRONMENT QT_QPA_PLATFORM=offscreen)
# The guards run here too: a check that only ever runs on a server is a check nobody notices
# going quiet.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
foreach(guard nothing_talks_to_the_console bytes_stay_utf8)
    add_test(NAME ${guard} COMMAND Python3::Interpreter ${CMAKE_CURRENT_SOURCE_DIR}/../tools/${guard}.py)
endforeach()
