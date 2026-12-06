# 聊天草稿与离线实验

- **独立网页**：[dist/chat-draft-standalone.html](dist/chat-draft-standalone.html) 是内嵌词表的网页产物，可直接打开；`dist/` 不纳入版本控制。
- **项目记录**：[聊天提交与离线验证](docs/CHAT-SUBMIT.md) · [词表研究](docs/RESEARCH.md) · [TSF 诊断与实测](docs/MSIME-TSF-ISSUE-DRAFT.md)。文档中的命令默认从本目录运行。
- **[剪贴板实验](clipboard/README.md)**：`clipboard/` 包含独立宿主、事务逻辑和测试。纯模拟测试：`node --test clipboard/test-clipboard-draft.cjs`。
- **导出数据**：`data/words-zh-cn.js` 虽然来自导出，但也是网页和脚本的输入，不是可随意清理的构建产物。
- **其他离线原型**：构建脚本、页面源码和探针保留在根目录。
- **本机工具与产物**：`.tools/` 和 `ghidra-work/` 保持原位，包含依赖、分析工程、日志和构建产物。

这里没有经过验证的游戏内安装方案。
