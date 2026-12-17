# Freefall Desktop · Windows 中文预览版

在 [Windows Desktop 构建记录](https://github.com/wantwant123/freefall/actions/workflows/windows-desktop.yml) 中进入成功的运行，下载 **Freefall-Desktop-x64**。解压后双击 MSI，安装完成后从开始菜单打开 **Freefall Desktop**。程序内置 Python，缺少 WebView2 的电脑首次安装需要联网。预览包未签名，企业设备可能限制运行。

## 第一次使用

1. 点击「试用离线演示」，确认内置服务和应用可以通信。样例使用固定指令和模拟桌面，不读取真实画面。
2. 在「模型设置」中选择服务。自定义 OpenAI 兼容地址通常以 `/v1` 结尾，服务需要支持图片输入和流式 Chat Completions。也可以选本机已有的 Ollama 视觉模型。远程地址要求 HTTPS。每次保存替换当前配置，密钥仅在同一服务商和同一地址下复用。
3. 「获取模型」会访问服务的模型列表接口，也可以手动填写模型名称。「测试连接」用生成的图片做一次识别测试，可能产生服务费用。
4. 打开一个普通权限的应用，例如记事本。点击「选择应用」，选择窗口并输入任务。按 Enter 提交，Shift + Enter 换行。
5. 先用「模拟执行」查看计划。要实际操作，选择具体应用，切换到「后台执行」，核对共享和操作范围后再确认。建议用空白文档测试，检查结果后再处理正式内容。

## 范围与限制

- 除离线演示外，模拟执行也会在同意后将任务和画面交给选中的服务。指定应用按进程实例绑定，屏幕帧覆盖该进程在目标显示器上的可见窗口，辅助功能还会读取该应用的控件文本。全屏仅支持模拟，范围为主显示器。
- 可以点「停止」或在普通权限窗口中连按两次 Esc，已生效的操作无法撤销。操作确认最多等待 30 秒，超时拒绝。每个任务独立启动一个仅本机可访问的服务，退出时回收。会话列表仅在当前窗口中保存，不会把上一条任务自动作为下一条的上下文。
- 当前只保存一个模型。删除 Windows 凭据管理器中名为 `Freefall Desktop/model/v1` 的普通凭据可清除配置。卸载软件不会主动删除此凭据。
- 部分应用不支持后台输入，组合快捷键和跨应用接管未开放。语音和悬浮窗未接入。原版 CLI 仍可独立构建。

## 开发与验证

在仓库根目录、Windows x64 上使用 Rust MSVC、Node.js 22.12+、Python 3.13、WebView2 和 Visual Studio C++ 构建工具，运行 `pwsh clients/windows-desktop/build.ps1`。安装包位于 `clients/windows-desktop/src-tauri/target/release/bundle/msi/`。仅在干净的测试机运行 `check.ps1`，它会安装和卸载软件。

- 前端预览在本目录运行 `npm ci` 和 `npm run dev`。浏览器没有 Windows 凭据和任务执行能力。
- Rust 桌面端使用独立 Cargo.lock。非 Windows 主机可在 `src-tauri` 目录用 `cargo check --lib --target x86_64-pc-windows-gnu --locked` 检查 Windows 代码。实际资源编译和 MSI 打包在 Windows 上完成。
- 为 `FREEFALL_TEST_PYTHON` 指定已安装本仓库 Python 包及其依赖的解释器绝对路径，然后在 `src-tauri` 运行 `cargo test --lib --locked -- --include-ignored` 可验证离线演示。
