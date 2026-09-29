# Third-party notices / 第三方许可

SoundScene's original code, documentation, and artwork are released under the [Unlicense](LICENSE). Third-party software keeps its own license; the project's license does not replace those terms.

声景原创代码、文档与美术资源采用 [Unlicense](LICENSE)。第三方软件保留各自的许可，不能因声景开放源码而免除其许可要求。

## NAudio

- Components: `NAudio.Wasapi` and `NAudio.Core`, version 2.2.1.
- Project: <https://github.com/naudio/NAudio>.
- License: MIT; Copyright 2020 Mark Heath.
- The complete notice is preserved in [NAudio-LICENSE.txt](src/SoundScene/Assets/NAudio-LICENSE.txt) and distributed as `Assets/NAudio-LICENSE.txt` with the application.
- Redistributors must retain the NAudio copyright and permission notice as required by its MIT license.

## Microsoft .NET

Source builds use the .NET SDK. The framework-dependent application requires the .NET Desktop Runtime. The offline installer embeds an unmodified Microsoft runtime installer; its version, source URL, and SHA-512 are recorded in [installer/runtime.json](installer/runtime.json).

The .NET runtime is a separate Microsoft distribution governed by its own accompanying terms and third-party notices. SoundScene's Unlicense does not relicense that distribution. See the [official .NET repository](https://github.com/dotnet/runtime) and the [Windows installation documentation](https://learn.microsoft.com/en-us/dotnet/core/install/windows).

## Build tools and Windows assets

[Inno Setup](https://jrsoftware.org/isinfo.php) is required to build the installer. Its compiler and the .NET SDK are not included in this source repository. Their original terms apply.

The application references fonts installed by Windows, including Segoe Fluent Icons and Segoe MDL2 Assets. These font files are not redistributed in this repository.
