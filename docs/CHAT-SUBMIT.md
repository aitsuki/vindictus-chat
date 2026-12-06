# 聊天提交入口：离线调查

仅分析从国服资源包导出的副本。未使用 UIA、未附加游戏进程，未修改安装目录，未操作正在挂机的角色。使用经 SHA-256 校验的 FFDec 26.5.0 导出 AVM1/ActionScript 脚本；Ghidra 核对了 64 位客户端的原生回调注册。

## 已确认

- `.tools/gfx-v2/scripts/frame_1/DoAction.as:6077`：聊天输入框获得焦点时，回车调用 `sendChatMessage()`，随后移出输入焦点。但独立聊天窗口有另外的 `OnEnterInGameClient` 分支，不能把常规分支当成所有窗口模式的覆盖证明。
- 同文件 `:7709`：`sendChatMessage()` 读取 `inputText.text`，处理换行、标记和命令，再进入分频道提交逻辑。`:7800–7835` 中，普通频道、小队、公会、密语和群聊共用此函数，但通过不同的 `fscommand` 回调把内容交给原生客户端；群聊附带群编号，密语等路径另有参数。`.tools/client-chatpanel-v2.log` 和 `.tools/client-chatpanel-routes.log` 里的原生回调注册与这些路由一致。
- 同文件 `:7860`：提交路径汇合后无条件调用 `clearChatInput()`，没有等待发送结果。`:7312` 显示该函数直接把 `inputText.text` 设为空。这解释了命中过滤时原文仍然消失；这不是服务器指示输入框清空的证据。
- 旧版 `ChatPanel.gfx` 也有提交入口，但脚本不同：`.tools/gfx-legacy/scripts/frame_1/DoAction.as:3731` 的 `sendChatMessage()` 调用 `:3821` 的 `_sendChatMessage()`。不能认为仅处理 V2 就覆盖旧界面。

## 设计判断和限制

如果目标是正常打字、按回车时自动改写，合适的层是界面解析出消息正文之后、正文交给分频道回调之前；保留频道、命令、群编号、密语收件人以及原有发送检查。已用独立测试夹具验证这些边界，没有在正式服验证。尚未验证资源重编译后能否被游戏加载、资源覆盖是否受支持，或离线安装是否可用。没有修改安装目录。

验收目标是在游戏原聊天框正常打字、只按一次原有回车；不增加快捷键，不用系统键盘钩子、剪贴板或外部界面。默认 `草 → 愺`、`w → vv`，其余命中按参与匹配的字符数替换为等量星号（如 `奶子 → **`、`奶妈 → 奶*`）。全星号或纯空格仍交给原流程，不要求服务器接受；空输入保留原行为。独立网页和热键只是早期原型，不是该目标的交付方案。

## 已生成的离线原型

- `.tools/ChatPanel_V2.full.gfx` 内含 60,266 条去重后的词条，以及 `replacements.json` 中的替换规则。SHA-256 `194263fb0a2b61f2ba91cc6afb70c2180f876e0a0993ae191de02a8956dabebb`。与原资源相比，521 个顶层标签中只有一处 `DoAction` 标签改变；这不意味着该标签中所有未编辑函数的指令都逐字节一致。
- 没有新增“全星号/空白则取消”的检查。测试捕获到 `PartySay.**` 和保留三个空格的 `GuildSay.   ` 提交；未输入任何内容就按回车，仍按原脚本的前置规则处理。客户端下游或服务器是否接受这些提交尚未验证。
- `offline-chat-rewrite.as` 实现改写，`node build-offline-chat.cjs --full` 生成 FFDec 导入文件，`node test-offline-chat.cjs --roundtrip --full` 对重编译再反编译的源码切片做离线路由测试并逐条核对词表。测试验证了正文、密语收件人、群编号、斜杠命令、全星号及纯空格；使用模拟的原生回调，不是 AVM1/Scaleform 运行时测试。

## 独立 Ruffle 字节码测试

```sh
npm install --prefix .tools/ruffle-chat-deps --ignore-scripts --no-audit --no-fund --save-exact @ruffle-rs/ruffle@0.8.0 playwright-core@1.65.1
node test-ruffle-chat.cjs
```

需要 Java、现有 FFDec 和 Chrome（非默认位置可设 `CHROME_PATH`）。`test-ruffle-chat.cjs` 用 FFDec 把生产原型的改写与提交脚本和 `ruffle-chat-harness.as` 编译为独立标准 SWF。测试把样本文字直接放进真实 AVM1 `TextField`（不是 IME 测试），再让浏览器给该输入框按一次回车；收集模拟回调，断言调用次数、原路由、正文和清空行为。测试页面只用回环地址；不连接游戏服务器。

本机十一项全过：含 `奶子` 和 `奶.子` 均转为 `**`、三空格原样提交、空输入无提交、收件人／群编号不变及斜杠命令保持原行为。完整 60,266 条词首次提交（包含懒建词表索引）在夹具里约 4 秒，后续样本 0–1 毫秒。这个启动开销值得在正式使用前优化，但不能用它推断国服客户端耗时。本测试不运行原始面板、游戏的 `fscommand` 回调、Scaleform 或国服资源加载器。

## 可见的离线演示

运行 `node test-ruffle-chat.cjs --demo`，打开打印的 `/demo` 地址（仅监听 `127.0.0.1`，30 分钟后停止）。点「填入群聊示例」，点白框，按一次普通回车。页面显示原草稿 `习惯`、正文 `*惯`、模拟群号 `42`、提交 `1` 次。`node test-ruffle-chat.cjs` 还会自动跑这一整步并生成 `.tools/ruffle-chat/demo-proof.png`。展示的是 AVM1 离线夹具及模拟回调，不加载或操作正式客户端，也不发送群消息。

## 正式客户端的加载方式核查

- 原版 `scaleform/ChatPanel_V2.gfx` 来自本机 `hfs/95D0059A73FCBB2F49597A127CFFC2CEA20EEA05_00001.hfs`。在当前安装目录及相邻目录的有界检查内未发现可直接使用的聊天插件目录或接口说明。
- 安装版 `GameInfo.txt` 有通用的 Source `FileSystem/SearchPaths`，列出游戏目录和 `..\\source`。没有面向玩家的自定义聊天资源配置，也不能从这些通用搜索路径推断散文件对 HFS 资源有覆盖优先级。原生回调及面板名引用见 `.tools/client-chatpanel-loader.log`，其中没有验证受支持的资源覆盖方法。
- 检索国服官方指南，未找到正式服自定义聊天界面资源的安装文档。[世纪天成违规处理条例](https://cms.tiancity.com/declaration/punish_rule/cmh.html) 将外挂、脚本等第三方工具和以修改客户端等方式非正常获利列为违规；该条文并未单独裁定此原型。没有把原型放入游戏目录，也未做加载试验，所以结论是「没有找到受支持且经过验证的安装途径」，不是「已证明无法技术加载」。

- 当时未找到能与正式客户端和账号隔离的本地测试环境，因此未做加载实验，也没有可验证的安装步骤。

资源身份：`ChatPanel_V2.gfx` SHA-256 `3cc21f52e42461ac1a4d637afa976ffc128741f99ed78e6554a8a75a50e67169`；`ChatPanel.gfx` SHA-256 `36fecba9cf6c217d6016b5956958694b8713d6e58b3b6843da6052b2d5fb856e`。地址和行号对应这批文件，脚本为反编译结果，不是官方源码。
