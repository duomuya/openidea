# FBIP 中间件 - 使用文档

## 功能说明

在 OpenIDEA 内一键启动/调试 FBIP（YonBIP）中间件，替代 IDEA 插件 `fbip_patch` 的启动功能：

- **Home 配置**：选择 NC Home 目录（如 `F:\yonyou_home\8.1`），读取 `ierp/bin/prop.xml` 的 domain 地址；配置持久化到项目设置。
- **工程转换**：把普通工程转为 FBIP 工程骨架（`META-INF/module.xml`、`src/{client,public,private}`，空工程生成默认 application），与插件的 `renderToNCCModule` 一致；可生成 `generators/fbip.toml`。
- **更新 Home 类路径**：扫描 Home 的 jar 按插件 `LibraryUtil` 的分组写入 Project Structure 库（jdtls 补全与编译可见），手工配置的库保留。
- **启动 FBIP 中间件（先运行再调试）**：复刻 Home 的 `startup.bat` 有效命令——`NCStarter` + `uapSetupCmdLine.bat` 的四个 jar（`starter.jar`、`tools.jar`、`ant-launcher.jar`、`cnytiruces.jar`）+ 其属性与环境变量；不再使用全量 classpath（那会让启动爬行）。启动后自动附加到 JDWP 端口 5005——NCStarter 派生的服务器 JVM（`AloneBootstrap start`）自带 `-agentlib:jdwp=…address=5005` 监听，断点可命中插件与 NC 代码；配置上的「调试启动」走同一流程（运行 + 附加，先等端口打开再附加）。
- **直接调试 FBIP 中间件**：与 IDEA 插件 `ServerDebugAction` 一致——`ufmiddle.start.tomcat.StartDirectServer`（或 Home 的 `core.jar` 里的 `wj` 变体）作为 application 配置，classpath 取模块 `${classpath}`（「更新 Home 类路径」注册的库），`uap.hotwebs=nccloud,fs,fbip`（webapp 名单而非目录），`shortenCommandLine=jarmanifest`。java-debug 直接拉起这个 JVM 并从第一条指令就挂上调试器——单会话、无需先运行，Stop 即停服务。这是 IDEA 里「直接调试」的姿势。
- **启动 FBIP 重量端**：`JStarter`，地址取 `prop.xml` 的 domain。
- **就绪检测**：启动时通知「正在启动」，后台轮询 `http://127.0.0.1:<端口>/fbip/resources/uap/rbac/login/main/index.html`，返回 200 后通知「已就绪」并给出地址；15 分钟未就绪提示查日志。
- **运行配置持久化**：启动保存 `application:fbip:middleware` / `application:fbip:client` 运行配置（只存一次，改过的参数下次沿用），可在运行配置里编辑 VM 参数。配置表单会自动填好主类与 VM 参数（2026-12-24 修复：此前表单为空、且保存会丢掉 VM 参数——若旧配置已损坏，下次启动会自动修复）。

## 代码位置

- `crates/ide-fbip/`：Home 配置、工程转换、类路径分组、启动命令构造（NCStarter / JStarter）、Home 探测。
- `crates/ide-host/src/ops/fbip.rs`：`fbip_home_load`、`fbip_convert_project`、`fbip_update_classpath`、`fbip_launch`、`fbip_wait_server`（HTTP 就绪轮询）、`fbip_wait_port`（TCP 端口等待，等 JDWP）。
- `src/features/fbip/`：动作、Home 配置弹窗、就绪与附加调试通知、旧配置修复。
- `src/features/debugger/actions.ts`：通用「运行 + 附加」调试分支（配置声明 `debugAdapter: java-debug` + `params.debugPort` 时走此路径，IDEA 的 Remote JVM Debug 概念）。

## 使用

1. 工具窗口 → FBIP → Home 配置，选择 NC Home。
2. 右键工程 → 转为 FBIP 工程（可选）；「更新 Home 类路径」。
3. 「启动 FBIP 中间件（先运行再调试）」：等「已就绪」通知后访问 `http://127.0.0.1:8090/fbip/resources/uap/rbac/login/main/index.html`（端口取 prop.xml）；调试器自动附加，直接打断点。
4. 「直接调试 FBIP 中间件」：一步启动即调试（与 IDEA 插件一致），断点从启动第一行就生效；等「已就绪」通知后访问同一地址。
5. 只想运行不附加：在运行配置列表对「FBIP 中间件」点运行。

## 常见问题

- **URL 一直转圈**：中间件还在启动（模块部署 + Tomcat 需几分钟），等「已就绪」通知再访问；或看运行控制台输出。
- **启动报 `Failed to load ESAPI.properties as a classloader resource`**：运行配置的 VM 参数（含 `-Dorg.owasp.esapi.resources`）被丢掉了——旧版本表单保存的 bug，已修复且下次启动自动修复配置；服务器仍能启动，此错不致命。
- **调试报 "Unauthenticated Java debug sessions are disabled"**：旧版 java-debug（<0.60.1）不接受 v2 会话，jdtls 启动参数需带 `-Djava.debug.allowUnauthenticatedLoopback=true`（本仓库已在 `ide-sdk/src/jdtls.rs` 默认加上）。
- **jdtls 报 "Timed out waiting for client connection on legacy loopback debug session"**：调试会话连接窗口问题，已修（`updateDebugSettings` 前移 + `java.debug.dap.handshakeTimeoutMs=120000`）。
- **WebView2 报找不到运行时**：环境变量 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` 指向了被更新清理的旧版本目录，清空该变量即可。
- **启动慢**：确认运行配置的 VM 参数没有把 classpath 换成全量 Home 库；正确姿势是 NCStarter + 四个 jar（见上）。
- **直接调试启动后网页访问不了、端口监听但请求全超时**：中间件启动卡死。看 `Home/nclogs/server/nc-log.log` 结尾——若是 `NoSuchMethodError: com.google.common.base.Preconditions...`，是 Home 里旧版 `google-collections-1.0.jar`（modules/uapbs/META-INF/lib）在 classpath 上排到了 `external/lib/guava-32.1.3-jre.jar` 之前导致数据库连接池初始化失败；jstack 看中间件主线程会卡在 `UAPDBConnectionPool.getConnection`。此问题已在 `apply_library_classpath` 修复（注册顺序恢复），若旧包出现请升级；临时规避：用「启动FBIP中间件（先运行再调试）」（NCStarter 路径不受影响）。
