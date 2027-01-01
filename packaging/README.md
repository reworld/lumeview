# LumeView 便携包分发清单

本目录维护 LumeView 的 Windows 便携包管理器清单：

## Scoop（`scoop/lumeview.json`）
- 对齐 GitHub Releases 产物 `lumeview-windows-x64.zip` 与 `SHA256SUMS.txt`，内置 `checkver: "github"` 与 `autoupdate`。
- 发布新版本 tag 后，将 `version` 与 `hash` 同步为对应 Release 的 `SHA256SUMS.txt` 哈希，即可直接推送到个人 Scoop bucket 或 `scoop-extras`。
- 本地验证安装：
  ```powershell
  scoop install .\packaging\scoop\lumeview.json
  ```

## WinGet（`winget/`，含 `en-US` 与 `zh-CN` 双语清单）
- 采用 `InstallerType: zip` + `NestedInstallerType: portable` 模式（无需管理员权限，自动注册 `lumeview` 便携命令别名）。
- 发布 GitHub Release（例如 `v0.6.5`）后，运行配套脚本自动写入版本号与 `SHA256SUMS.txt` 中的哈希并执行 `winget validate`：
  ```powershell
  .\packaging\update-winget-manifest.ps1 -Version 0.6.5 -Sha256 <SHA256_FROM_RELEASE>
  ```
- 校验通过后将 `packaging\winget\` 下的 4 个 YAML 文件提交 PR 至 `microsoft/winget-pkgs` 的 `manifests/r/Reworld/LumeView/<version>/`。
