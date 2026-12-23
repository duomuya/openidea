OpenIDEA（含用友补丁）Windows 打包说明
======================================
环境要求：
1. Node.js 22.22.2 或更高（22.x 版本线）
2. pnpm（npm install -g pnpm）
3. Rust stable（rustup，默认工具链 x86_64-pc-windows-msvc）
4. Visual Studio Build Tools（C++ 生成工具）+ Windows SDK
5. WebView2 Runtime（Windows 10/11 通常已自带）

打包步骤（解压后在 openidea 目录下执行）：
  pnpm install
  pnpm tauri build

产物：
  target\release\bundle\msi\*.msi
  target\release\bundle\nsis\*-setup.exe

如只需要免安装 exe：
  pnpm tauri build --no-bundle
  产物：target\release\openidea.exe

说明：
- 压缩包已排除 node_modules、target、dist、.git；首次编译会下载依赖，耗时较长（约 30~60 分钟）。
- 用友补丁功能已包含在源码中：项目视图/提交窗口右键「用友补丁」、Git 日志右键「用友补丁」、导出弹窗内搜索并添加类/文件。
