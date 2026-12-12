# Huawei Health 17.0.10.300: ArkUI-X and native libraries

We checked 23 Ark files and 174 native libraries. The library count includes 68 files in three ZIP archives inside the APK. The names and headers do not identify a specific Watch D3 command. This result does not exclude use of these components with a watch.

Source: APK, 289,300,035 bytes. SHA-256: `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119`.

See [pulse-d3-apk-native.csv](pulse-d3-apk-native.csv) for the file names. Each row identifies one group in one container. The groups do not overlap. The `member_basenames` column lists each name once per row. A semicolon separates the names. The file counts include each version for each application binary interface (ABI).

## File counts and sizes

| Location | Files | Uncompressed bytes | Compressed bytes in the direct container |
|---|---:|---:|---:|
| ArkUI-X system components | 22 | 486,012 | 190,069 |
| ArkUI-X application: modules.abc | 1 | 19,870,364 | 7,778,310 |
| APK/lib/arm64-v8a | 54 | 169,226,368 | 64,417,698 |
| APK/lib/armeabi-v7a | 52 | 107,703,896 | 52,597,437 |
| assets/arkui-x-libs-64.zip | 33 | 10,260,648 | 4,072,293 |
| assets/arkui-x-libs-32.zip | 33 | 6,642,476 | 3,373,184 |
| assets/bundle_plugins/PluginHiAiEngine.zip: .so files only, both ABIs | 2 | 757,268 | 483,815 |
| **Total for this section** | **197** | **314,947,032** | **132,912,806** |

The outer APK contains 129 of these entries: 23 ABC files and 106 SO files. Their uncompressed size is 297,286,640 bytes. The other 68 SO files have an uncompressed size of 17,660,392 bytes. Do not count these 68 files as separate entries in the outer APK. Do not add their sizes to the sizes of their parent archives. The compressed total does not give the APK size or the installed size.

All 174 SO files have little-endian ELF headers of type ET_DYN. The 174 files have 88 different file names. There are 88 ARM64 files (ELF64, e_machine=183) and 86 ARMv7 files (ELF32, e_machine=40). Only ARM64 has `libGwiVdr.so` and `libTrackProcessNew.so`. The latter has the same SONAME as `libTrackProcess.so`. The two archive entries are different. We compared the ABI pairs by path and file name, not by SONAME alone.

Two more files have type ET_DYN but no .so extension: `assets/libwbsafeedit` (ARM) and `assets/libwbsafeedit_64` (AArch64). The resource inventory covers these files. This table and the CSV exclude them.

## Classification without special access

| Class | Files | Uncompressed bytes | Assessment |
|---|---:|---:|---|
| direct | 0 | 0 | No evidence in this set confirms a specific Watch D3 command. |
| shared | 134 | 217,984,916 | User interface, system services, device trust, storage, data processing and codecs. Other functions can also use these components. |
| non-watch | 58 | 77,059,712 | The primary function is not direct communication with a watch. Examples: maps, routes, sleep, breathing, stress, sport analysis, other devices, graphics, voice and diagnostics. Input data can come from a watch. |
| opaque | 1 | 19,870,364 | The internal functions of the Ark application file are not known. |
| unknown | 4 | 32,040 | We cannot assign a function to libTransform.so or libcountjni.so. Both ABIs include both files. |

- **Device trust.** On both ABIs, `libhichain_sdk_jni.so` lists `libcrypto_shared.so` and `libc_secshared.so` in DT_NEEDED. These dependencies do not identify three separate D3 functions. They do not prove that a connection used these libraries.
- **File names.** The DT_NEEDED list for `libmodel.so` includes three libraries with the suffix `-wear.so`. Its public JNI names refer to animated wallpaper analysis. The suffix does not identify a watch transport. The library `libarkui_radio.so` requires `libarkui_android.so`. Its metadata includes the UI name RadioGroup. This is not evidence of Bluetooth communication. A GNSS library name does not prove that the application sends assistance data to a watch.
- **Nested ZIP archives.** All 66 ArkUI-X SO files require `libarkui_android.so`. The HiAI plugin contains two ABI versions of `libopus_voicekit.so`. The presence of this codec does not prove that the watch supports calls.
- **Ark.** All 23 files have a PANDA header. Each file size agrees with its header. The 22 files in `assets/arkui-x/systemres/abc/` have version bytes `18 00 00 00`. This group includes 14 components with the prefix ark and eight support modules. The file `assets/arkui-x/arkuix/ets/modules.abc` has version bytes `0C 00 06 00`. We did not decompile the file. The header alone cannot identify its watch functions.

## Method and limits

We checked the local ZIP directories, file headers, CRC values, paths and sizes. We checked ELF class, type, machine, SONAME and DT_NEEDED. We used file names and public JNI and ELF symbol names to estimate the function of each group. We did not examine function bodies, load libraries or run the application.

This assessment needs no special device access, account or live watch. It contains no application code, keys, personal data or binary files. The CSV confidence column indicates confidence in the classification, not device support. A missing name or dependency does not exclude dynamic JNI registration, runtime loading or calls from another layer. Separate evidence is necessary to confirm the commands and the device response.

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
