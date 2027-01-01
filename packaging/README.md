# LumeView 便携包分发清单

本目录维护 LumeView 的 Windows 便携包管理器清单：

## Scoop（`scoop/lumeview.json`）
- 对齐 GitHub Releases 产物 `lumeview-windows-x64.zip` 与 `SHA256SUMS.txt`，内置 `checkver: "github"` 与 `autoupdate`。
- 发布新版本 tag 后，将 `version` 与 `hash` 同步为对应 Release 的 `SHA256SUMS.txt` 哈希，即可直接推送到个人 Scoop bucket 或 `scoop-extras`。
- 本地验证安装：
  ```powershell
  scoop install .\packaging\scoop\lumeview.json
  ```

## WinGet（`winget/` 模板，计划于 `v0.6.5` 双语就绪后正式提交）
- 采用 `InstallerType: zip` + `NestedInstallerType: portable` 模式（无需管理员权限，自动注册 `lumeview` 便携命令别名）。
- 待 `v0.6.5` 英文界面完成后，替换 `PackageVersion` 与 `InstallerSha256`，运行 `winget validate --manifest .\packaging\winget\` 通过后提交至 `microsoft/winget-pkgs`。
