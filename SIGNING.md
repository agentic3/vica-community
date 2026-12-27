# Code signing policy

**Status · 3.0.0**

VICA wird als Quellcode bereitgestellt. Es gibt zurzeit keinen freigegebenen Windows-Installer und keine aktive Signatur durch einen externen Dienst. Lokale Builds sind unsigniert.

VICA is distributed as source code. There is currently no official Windows installer or active third-party signing service. Local builds are unsigned.

## Windows

The [manual build check](.github/workflows/installer.yml) builds the NSIS installer from `main` on a GitHub-hosted Windows runner. It neither signs nor uploads the executable.

For an official Windows download, build the reviewed commit with the locked dependencies. Verify the applicable notices for the actual distribution. Sign the application and NSIS uninstaller before packaging, then sign the final installer. Use timestamped Authenticode signatures. A maintainer must approve each release.

Check the setup signature and publisher before running it in a clean test environment. After installation, run the following in the same environment. Set `$publisher` to the complete certificate subject confirmed independently with the signing provider.

```powershell
.\app\scripts\verify-release.ps1 -Setup '.\VICA_3.0.0_x64-setup.exe' -InstallDir "$env:LOCALAPPDATA\VICA" -ExpectedPublisher $publisher
```

The script checks the installer, installed program and uninstaller. Only publish the SHA-256 checksum of the final installer after these checks and installation, launch and removal tests pass.

## Privacy

VICA saves screenshots and recordings locally. Text correction is disabled by default. Setup can request a model list and send a test sentence to the provider you select. When you invoke correction, the selected text and the configured instruction or writing profile go to that provider. Check the provider's privacy terms before sending sensitive material. A local Ollama instance can process requests on your computer. Never share credentials in public reports.
