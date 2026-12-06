# 国服《洛奇英雄传》聊天过滤（64 位客户端，静态分析）

目标：`C:\TCGameApps\cmh\zh-CN`。只读游戏安装目录；没有启动游戏、附加进程、发消息或修改游戏文件。Ghidra 12.1.2 和 HFSExtract v0.3.0 已校验发布包 SHA-256 并解包至 `.tools/`。Ghidra 工程在 `ghidra-work/`，日志在 `.tools/`。

## 已确认

- `client.dll` `0x180374ad0` 处的接口初始化把 `SQLITEWRAPPER004` 存入 `0x1821939a0`（`.tools/client-init.log`）。`0x18139c2e0` 先调用该接口的 `+0x3a8` 槽：命中分支显示 `GameUI_Heroes_Chat_Forbidden`；另一分支才封装输入并交给后续发送接口（`.tools/client-analysis.log`）。提示分支还可能受 `ForbiddenReport` 配置影响，因此不能推断命中时一定没有任何网络活动。
- `engine.dll` 的 `SQLITEWRAPPER004` 注册入口为 `0x180008af0`，构造器 `0x1802af150` 给实例装入虚表 `0x180aab110`；`+0x3a8` 指向 `0x1801e46c0`。这里首次调用会走 `0x18030d360` 读取由 `ForbiddenWordsTableName` 指定的表，执行 `SELECT ForbiddenWord FROM '%s';`，并把结果逐行加入过滤器。入口还调用由 `ForbiddenWordUpdateURL` 和 `ForbiddenWordUpdateInterval` 控制的更新逻辑（`.tools/engine-filter-call.log`、`.tools/engine-analysis.log`）。这证明至少有一条发送前的本地检查路径，也说明包内静态词表不一定等同于实际运行时词表。
- HFSExtract 成功列出 `hfs/` 的 9,232 个资源包、355,834 项条目。包 `C59FDBADFBB93D8024D3F2CB516F696D6D8A9B78_00000.hfs` 的 `sqlite/heroes.db3` 有额外包装。根据 `FileSystem_Stdio.dll` 中的周期异或路径和 DB 页结构恢复了近似掩码，再用同样包装的国服 UTF-16 本地化文件的字节分布恢复完整掩码（`.tools/recover-local-db.cjs`、`.tools/recover-local-key.cjs`）。解出的 `.tools/artifacts/sqlite/heroes-decoded.db` 通过 SQLite `PRAGMA integrity_check`。解出的中文本地化将 `GAMEUI_HEROES_CHAT_FORBIDDEN` 显示为「输入的文字中有禁用词汇。」
- `FeatureMatrix` 的 `ZH-CN` 列指定 `ForbiddenWords_zh-CN`，共 60,277 行，去重后 60,266 个非空词。该表包含独立的「习」「草」，不包含独立的「习惯」「惯」「奶」。另有独立的「妈」和原始词条 `w.`。因此「习惯」命中「习」，「奶妈」命中「妈」；用户随后实测单独「奶」可正常发送。REA 词表证据：`ev_e2395c93a6476a199ebe051432d20da1fcfb98ff3f89551fa6eea427d07ae2fd`；解码库 SHA-256 `f6e4977cd63c843c7c736c5f4b1abcf9c1535602fe5c1cb49a1c18b60309ca95`。
- `FeatureMatrix` 的 `ForbiddenWordUpdateInterval` 为 `10`；配置的 HTTP `ForbiddenList.txt` 本次 GET 返回 200，原始 16 字节为 UTF-8 BOM + `[Forbidden]` + CRLF，没有附加词条（`.tools/online-filter.headers`、`.tools/artifacts/online-forbidden.txt`）。这只证明本次公开响应为空，不覆盖其他时间、客户端实际收到的数据、其他检测分支或服务端规则。
- 用户实测 `w` 和「奶妈」均出现「输入的文字中有禁用词汇。」，截图可见「你好」与「奶」正常显示。`engine.dll` 的 `0x18000a3b0` 和 `0x18000a3e0` 初始化了过滤器跳过的字符集（原始 UTF-16 数据分别在 `0x180ac4550`、`0x180ac45a0`）。`0x1803d5720` 入树前会跳过其中的字符并对 ASCII 做大小写归一化；`0x1803d6390` 的匹配也跳过这些字符。国服默认设置使用不含数字的字符集，其中含半角句点及空格，所以 `w.` 作为词条实际上可命中单独的 `w`。证据：`.tools/engine-ignore-chars.log` 和 `.tools/engine-analysis.log`。
- 提交后输入框清空来自用户反馈。导出的 `ChatPanel.gfx` / `ChatPanel_V2.gfx` 都含 `clearChatInput` 和 `sendChatMessage`；仅凭这些字符串不能确认清空的精确时序。

文件 SHA-256：`client.dll` `6660336975725d2ce91df4e66e62c673b31d7c80c814048c2a6742e114fb05b9`（REA `open_binary`）；`engine.dll` `ecdfab25f58473196d35aeb91f98df77a49c9b0ca18264717432f37a430fe0c7`；导出的 `heroes.db3` `368ab6a1527cd21331afcb71911e142de29b41a9ca282d980dd0bac1c11a4ce2`。地址是该版本的静态虚拟地址，不是运行时地址。另用 `pe-refs.cjs` 对 RIP 相对引用和 PE unwind 范围做定位；最终分支判断以 Ghidra 输出为准。

## 可用的草稿工具

双击 `chat-draft.html`，保留相对路径 `data/words-zh-cn.js`。输入后复制原文，在游戏里手动粘贴。页面保留草稿，对导出的国服词表使用 ASCII 大小写归一化，跳过已确认的标点和空格，并把匹配位置映射回原文。自定义词单独用字面匹配。这不是对客户端全部规则的复刻。不联网，不改写内容，不自动发送。浏览器阻止自动复制时，页面选中内容供手动 Ctrl+C；阻止本地保存时，保持页面打开即可保留本次草稿。

用 Node 验证了匹配范围、重复和重叠、草稿保存和重载、复制失败回退以及清空。没有实际从浏览器粘贴至游戏的测试。

## 游戏聊天框焦点：实测结论

- **Windows 外部接口**：用户目视确认空聊天框实际开合。开、关时 Win32 焦点及 UI Automation 元素始终指向同一个游戏主窗口，系统插入光标为空。另做两轮开合、五阶段共 80 次采样，并监听游戏的可访问性事件，未收到匹配的焦点、光标或文本选区事件。日志：`.tools/chat-focus-v2.log`、`.tools/chat-focus-v2-events.log`（本机产物，不入 Git）。
- **画面与按键**：低区画面测试两轮开合，未发现稳定的颜色变化块；细小闪烁光标不在该检测方法的能力范围内。Enter/Esc 推断原型能显示提示卡，但在游戏其他界面按 Enter 会误弹；鼠标状态不能解决邀请确认等情形。V2 暂停，未接入发送。
- **独立窗口与 TSF**：资源里的 `ChatPanelDetach` 国服配置为 `1`，聊天设置「最大化」绑定分离操作；本机 2560×1440 测试时客户端提示当前分辨率不支持，未产生第二个可见游戏顶层窗口。既有 [TSF 实测](MSIME-TSF-ISSUE-DRAFT.md)仅确认输入后可读回短标记，未确认空聊天框聚焦时有独有事件。没有实现进程内存读取。
- **V1 权限与边界**：本机 `heroes_x64` 的完整性级别为高，普通启动的悬浮框为中；V1 的模拟按键受 Windows UIPI 限制，本机用管理员身份启动工具。V1 用户实测可发送，常用流程见 [README](../README.md)；不回读聊天正文、也不确认服务器是否收件。
