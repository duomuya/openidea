# 用友补丁导出 - 实现文档

## 功能说明

在 OpenIDEA 源码内原生实现「给用友出补丁」（参考 IDEA 插件 `fbip_patch`），不依赖 WASM 沙箱，直接读工程与 `target` 产物并调用 IDE 增量编译。

入口：

- 项目视图/提交窗口右键 →「用友补丁」：iDOC、FBIP 8.2、项目源文件、增量编译并导出电档补丁、补丁清单（添加/清空）。
- Git 日志右键 →「用友补丁」：按所选多个提交的变更文件导出 iDOC / FBIP / 源文件补丁，超过 10 个提交先确认。

iDOC 规则与 IDEA 版一致：向上查找多模块 Maven 工程，按目录识别模块，`idoc-core` 展开到 4 个服务；Java 源码映射到 `target/classes`（其次 war 输出）的 class 及匿名类；资源文件进 `classes`；支持 war/SpringBoot 两种结构、含源码、升级 jar 空目录、前端补丁文件夹、YonBIP 工具包。补丁名：`YGD_{17位时间}_{JIRA}_{备注}_{开发}_{版本}`；FBIP 为 `patch_fbip{版本}_{12位时间}_{JIRA}_{备注}_{开发}`。

导出弹窗支持「搜索并添加到导出列表」：当前项目或指定目录，按文件名/文件内容（UTF-8，含 GBK 回退）搜索，跳过 `target/build/out/bin/.git/.idea/.svn/.gradle/node_modules`，最多 2000 条，勾选后重新映射加入导出表；支持导入/清空补丁清单。

## 代码修改

- 新增 `crates/ide-patch/`：模块识别、class 查找、路径映射、补丁名、zip、工具包、文件搜索（21 个单测）。
- 新增 `crates/ide-host/src/ops/patch.rs`：`patch_plan`、`patch_export`、`patch_search` 命令。
- 注册 crate/domain：`Cargo.toml`、`crates/ide-host/Cargo.toml`、`ops/mod.rs`。
- 新增前端 `src/features/yonyou-patch/`：右键菜单、Git 日志菜单、导出弹窗与搜索、补丁清单、增量编译、设置记忆。
- 新增提交菜单扩展点：`workbench/contributions/vcs.ts`、`features/vcs/log/commitMenu.ts`；`src/features/index.ts` 激活特性；`text/{en,zh}.json` 文案。

## 测试验证

1. `cargo test -p ide-patch`：21 passed（含搜索与 GBK 回退）。
2. 前端单测 9 passed：补丁名、弹窗搜索加入、补丁清单、Git 提交参数、提交菜单扩展点。
3. 真实工程 yyjr：`Application.java`→Present、`application.properties`→Copy、`BasePage.java`→Present(idoc-core 4 服务)；导出 11 条目 0 缺失，war 路径正确。
4. 应用内：右键「用友补丁」导出 `YGD_...zip`（2 文件，cloudrecord-docfile class+java）已实测；Git 日志多提交导出、弹窗搜索加入、补丁清单由组件/单测覆盖。

## 使用

项目视图/提交窗口/Git 日志选文件或提交 → 右键「用友补丁」→ 选择类型 → 核对或用搜索补充文件表 → 导出。导出目录默认工程根目录，可修改；开发者、版本、导出目录自动记忆。

## 已补齐（与原 IDEA 插件 fbip_patch 功能对齐）

- 导出电档前端补丁（项目视图右键）：解析 `package.json` 的 `build*` scripts 下拉（可自定义命令）；缺 `node_modules` 时自动 `npm install`；执行打包命令 → `build` 目录改名补丁名 → 压缩为 `YGD_{时间}_前端补丁_*.zip` → 删除临时文件夹；成功弹窗可打开补丁/打开目录。后端 `patch_frontend_info` / `patch_frontend_export`。
- 智能粘贴 Java 类（项目视图单个目录右键）：读剪贴板 Java 源码，去反编译头，解析 `package` 与类名，创建包目录并写 `<类名>.java`；文件已存在时确认覆盖；成功后「定位并打开文件」。后端 `patch_smart_paste`。
- 补丁清单持久化改为与 IDEA 插件相同的 `~/.fbip_patch_list.txt`（后端读写）：`patch_list_add` / `patch_list_load` / `patch_list_clear`；支持目录递归展开（上限 5000 个文件）、去重、清空前确认；导出弹窗「导入补丁清单」读同一文件。
- NCC 反编译工具（工具菜单）：`patch_ncc_info` / `patch_ncc_decompile`；扫描 `modules`（lib / classes / META-INF / client，分 public/private/client）、`hotwebs`（8.0 nccloud / 8.1 fbip 的 classes 与 lib jar，`ui*_nccloud.jar` 归模块）、`external`；可选覆盖/追加、CPU 占用→线程数；输出 `{输出目录}/{Home名}_sourcecode`，生成 `class_index.txt`（追加模式合并旧索引）与 `errors_*.log`；支持停止。反编译引擎内置 CFR 0.152（随 exe 嵌入，运行时解压到本地缓存，调用系统 `java`、`JAVA_HOME` 或 JetBrains IDE 自带 JBR）。
- 生成鉴权文件（工具菜单）：`patch_auth_scan_dirs` / `patch_auth_generate`；直接读取 `hotwebs/*/WEB-INF/lib/*.jar` 内与 `WEB-INF/extend` 下 `config/action/*.xml`，自动识别 BOM / XML 声明 / UTF-16 / UTF-8 / GBK 编码，输出 UTF-8 的 `AllActions.xml` 与带 URL 的 `AllActions_.xml`。
- 多语查找工具（工具菜单）：`patch_lang_locate_home` / `patch_lang_index` / `patch_lang_search` / `patch_lang_read` / `patch_lang_save`；索引 `langlib` 下 jar 内 `.properties`、`resources/lang` 下补丁多语、`hotwebs/{nccloud,fbip}/resources/*/public/lang/standard/**/*.json`，并解析 `ierp/language/*.lang`；范围 全部/后端/前端，区分大小写按行检索；双击结果打开编辑：jar 内资源保存生成 HOME 补丁 `resources/lang/<语言>/<资源模块>/<文件>`，其它原地保存；覆盖前自动备份 `<文件>_backup_yyyyMMdd_HHmmss`，保持原编码与 BOM；支持另存为、复制路径。
- 常用反编译器（工具菜单）：`patch_decompile_run`；三种模式：单个 jar 反编译、目录递归扫描（class + jar，保持层级）、Spring Boot 项目还原（识别 BOOT-INF / WEB-INF / 普通 jar，生成 `src/main/java`、`src/main/resources`、`lib`、`pom.xml`、`README.md` 并识别启动类）。
- 导出弹窗行为对齐：勾选的未找到/无法映射 class 文件先确认；>150 个文件先确认；FBIP 列顺序（项目/模块）；iDOC 搜索区仅 iDOC 弹窗显示；iDOC war 结构路径修正为 `webapps/{服务}/WEB-INF/classes/...`；Java 源码缺失 class 时勾选「包含Java源文件」仍导出源码。
- 设置持久化扩展：NCC Home、NCC 输出目录、鉴权输出目录、前端补丁弹窗字段（根目录、命令类型/预定义/自定义、JIRA、备注、开发、版本、导出目录）。

---

# FBIP 项目身份与类库导航（2026-12-19）

## 功能说明

1. **项目结构新增模块可选 FBIP**：`generators/fbip.toml`（id=fbip，name=FBIP Module，group=Java），
   出现在 New Project 与 项目结构 › Modules › + › New Module… 的 generator 列表里；创建出
   `META-INF/module.xml`（gb2312 声明，`{{name}}` 取模块名）与 `src/{client,public,private}` 空目录，
   并经默认 `onCreated` 登记进 `projectStructure.modules`。
2. **一键把当前项目变成 FBIP 项目**：action `fbip.convertProject`（Tools 菜单与项目视图右键
   FBIP 子菜单）→ 后端 `fbip_convert_project` 对项目根执行 `render_module`（写 module.xml、
   src 三目录、三目录全空时补默认应用类）→ 若已配置 Home 则自动执行一次
   `fbip_update_classpath` → 刷新根节点图标 → 通知结果。
3. **项目图标标识**：`src/features/fbip/decorations.ts` —— 项目根存在 `META-INF/module.xml`
   即注册 FileDecoration（provider `fbip`，icon=`package`，tooltip=FBIP 项目），覆盖根节点
   默认的 `module` 图标；打开项目、`fsChanged`（META-INF 变化）、转换后都会重探。
4. **更新 Home 类路径真正生效**（此前"没用"的根因与修复）：
   - 根因 A：写入 `projectStructure.libraries` 的是 `HomeLibrary{name, entries}`，而消费方
     （jdtls `referencedLibraries`、Project 视图 External Libraries、运行 classpath）的契约是
     `ProjectLibrary{name, classes, sources, javadocs, scope}`，`entries` 被静默丢弃、`classes`
     恒为空 → jdtls 从来不知道 Home jar 的存在；
   - 根因 B：直接 `settings.set` 绕过 `settings_set`，没有 `SettingsChanged` 事件、没有
     `lsp.reconfigure()`，运行中的语言服务不会刷新。
   - 修复：`fbip_update_classpath` 把 entries 映射为 classes，经 `ops::project::settings_set`
     正规路径写入（自动发事件 + reconfigure）；合并策略为"同名替换 + 保留手工配置的库"，
     上次写入的库名记在项目设置 `fbip.homeLibraryNames`（`ide_core::settings::FbipSettings`），
     换 Home 时旧分组不残留。
   - 生效结果：jdtls 的 `java.project.referencedLibraries.include` 收到 Home jar → import/
     引用可跳进类（jdtls fernflower 反编译的 `jdt://` 文档）；External Libraries 出现
     Home 分组（jar 归档可浏览）；运行/调试 classpath 同步包含。

## 代码修改

- `generators/fbip.toml`（新）；`crates/ide-scaffold`：`Def.dirs` 字段 + `write_files` 建空目录、
  `catalog.rs` SOURCES 注册 fbip。
- `crates/ide-core/src/settings.rs`：`FbipSettings{home_library_names}` + `Settings.fbip`。
- `crates/ide-host/src/ops/fbip.rs`：重写 `fbip_update_classpath`（形状映射 + 合并 + settings_set）、
  新增 `fbip_convert_project`，domain 注册。
- `src/features/fbip/`：`decorations.ts`（+测试）、`index.ts`（convert action、菜单、装饰初始化）。
- `src/bindings.ts`（gen:bindings 重新导出）、`src/platform/locales/text/{en,zh}.json` 新文案。

## 测试验证

- `cargo test -p ide-scaffold`（57 过，含 generator 文案目录校验）、`-p ide-fbip`（25 过）、
  `-p ide-host`（1015 过；2 个失败为本机环境：~/.m2/settings.xml 的 profile 污染、python venv）。
- 前端：tsc 全绿；oxlint/oxfmt 绿；fbip + locales + i18n + webkit 共 91+3 测试过。
- clippy：本轮新代码零告警（ide-fbip/ide-patch 的历史风格告警仍待统一清理）。

## 使用（验证步骤）

1. 打开一个普通项目 → Tools › Convert to FBIP Project（或项目右键 FBIP 项目工具）：
   根目录出现 `META-INF/module.xml`，**根节点图标变为 package**，通知提示已加载 N 个 Home 类库。
2. 项目结构 › Modules › + › New Module… → 列表选 **FBIP Module** → 输入模块名 → 得到
   带 module.xml 与 src 三目录的新模块，且出现在模块列表中。
3. Tools › Update Home Classpath 后：Project 视图 External Libraries 出现 Ant_Library /
   Middleware_Library / Module_* 等分组（可展开 jar）；Java 源码里 import 用友类 →
   Ctrl+点击 可跳进反编译视图。

---

# FBIP 项目/模块创建对齐原插件（2026-12-21）

对照原插件 `ModuleUtil` / `NCCModuleBuilder` / `createNCCComponent` 逐项核对，补齐缺口：

| 行为（原插件）                                                                                                               | 之前                                                               | 现在                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 组件/模块的 `src/{client,public,private}` 标记为 **source root**（`addSourceFolder`；`NCCModuleBuilder` 还会扫子组件三元组） | ❌ 完全没做 → Java 源码目录不被识别、jdtls 的 `sourcePaths` 收不到 | ✅ 三个入口全部标记：FBIP 菜单创建模块/组件、Convert to FBIP Project、New Module/New Project 的 FBIP Module generator；含子组件扫描；无 module 描述文件（`META-INF/module.xml`/`component.xml`）的目录不动 |
| New Project（generator）创建的 FBIP 项目根 source roots                                                                      | ❌                                                                 | ✅ generator `[settings.projectStructure] sourceRoots` 种子写入 `.openidea/settings.toml`                                                                                                                  |
| `module.xml`/`component.xml` 按声明的 **gb2312（GBK 字节）**写（插件 FileWriter 平台默认编码）                               | ❌ UTF-8 字节 + gb2312 声明 → 中文模块名乱码                       | ✅ Rust 侧 `write_gb2312`；generator 侧 `[[files]] encoding = "gb2312"`（scaffold 引擎新增该字段）                                                                                                         |
| 标记走正规 settings 写入（`SettingsChanged` + jdtls reconfigure）                                                            | —                                                                  | ✅ `settingsSet("project","projectStructure", …)`，Project 树源码文件夹图标即时变色                                                                                                                        |

其余核对项已对齐无需改动：组件目录树（src/resources/script/METADATA/META-INF）、默认 `Application<4位数字>.java`（空目录时生成）、module.xml/component.xml 结构、库挂载（openidea 为项目级库，新模块天然继承，等价插件的 `setLibraries(getAllNCCLibrary())`）。

**测试**：ide-fbip 26（含中文名 GBK 往返）、ide-scaffold 58（含 fbip generator 的 GBK 字节/源码根种子/空目录断言）、projectModules 4（标记合并与描述文件门控）、features/app 463、tsc/oxlint/oxfmt/文案测试全绿。
