# Vindictus Chat

下载：[VindictusChat-1.2.11.exe](https://github.com/aitsuki/vindictus-chat/releases/download/1.2.11/VindictusChat-1.2.11.exe)

洛奇英雄传弹出式聊天框：
- 支持任意输入法，比如微信输入法，不再受游戏限制
- 敏感词高亮和过滤，不再担心打了半天的消息被游戏吞掉
- 敏感词自定义替换，例如你可以将“w”替换成“vv”
- 支持历史记录，聊天框内按上下方向键可以看历史输入记录

chat-overlay-rs 是工具源码，使用rust + gpui 实现，需要迭代的话克隆仓库让AI帮你编译吧。

其它杂七杂八的东西都是研究过程中的产物，想问啥问AI吧，逆向敏感词使用 [REA](https://github.com/morluto/rea)

----

游戏内输入框，Enter 发送。
- 蓝色高亮是触发的敏感词，发送时会被替换成 `*`
- 金色高亮的是在设置界面替换后的非敏感词，可以直接发送不会被替换。

<img width="350" height="65" alt="image" src="https://github.com/user-attachments/assets/32fdebc4-6803-4812-b3b8-fcc27b41f33c" />


<img width="350" height="65" alt="image" src="https://github.com/user-attachments/assets/e4693b4f-8e1a-433e-84bf-b5e6d18d761e" />



设置界面，敏感词替换  
<img width="525" height="500" alt="image" src="https://github.com/user-attachments/assets/760f325f-11f0-4ae7-8f29-c39520aabc09" />





