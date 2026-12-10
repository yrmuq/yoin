#!/bin/sh
# Keep the AppImage excludelist and host graphics stack outside the bundle.
appimage_host_library() {
    case "$1" in
        ld-linux*|libanl.so*|libBrokenLocale.so*|libcidn.so*|libc.so*|libdl.so*|libm.so*|libmvec.so*|libnss_*.so*|libpthread.so*|libresolv.so*|librt.so*|libthread_db.so*|libutil.so*) return 0 ;;
        libGL*.so*|libEGL*.so*|libOpenGL.so*|libvulkan*.so*|libglapi.so*|libdrm*.so*|libgbm.so*|libgallium*.so*|libVkLayer_*.so*) return 0 ;;
        libX11*.so*|libxcb.so*|libxcb-dri*.so*|libwayland-*.so*|libfontconfig.so*) return 0 ;;
        libstdc++.so*|libasound.so*|libfreetype.so*|libharfbuzz.so*|libcom_err.so*|libexpat.so*|libgcc_s.so*|libgpg-error.so*|libICE.so*|libSM.so*|libusb-1.0.so*|libuuid.so*|libz.so*|libjack.so*|libpipewire-0.3.so*|libfribidi.so*|libgmp.so*) return 0 ;;
        *) return 1 ;;
    esac
}
