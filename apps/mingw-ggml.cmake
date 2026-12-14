# whisper-rs-sys asks rustc for static=ggml, which MinGW resolves as
# libggml.a. ggml clears the prefix after project(), so apply it once
# all of its targets exist. Leave shared libraries and MSVC untouched.
if(MINGW AND CMAKE_PROJECT_NAME STREQUAL "whisper.cpp")
    function(three_yiddish_static_prefix)
        foreach(lib ggml ggml-base ggml-cpu ggml-vulkan)
            if(TARGET ${lib})
                get_target_property(kind ${lib} TYPE)
                if(kind STREQUAL "STATIC_LIBRARY")
                    set_target_properties(${lib} PROPERTIES PREFIX "lib")
                endif()
            endif()
        endforeach()
    endfunction()
    cmake_language(DEFER CALL three_yiddish_static_prefix)
endif()
