// Standalone SWF fixture only. Never sends to the network or a game process.
var TALKTARGET_CHANNEL = 0;
var TALKTARGET_PARTY = 1;
var TALKTARGET_GUILD = 2;
var TALKTARGET_WHISPER = 3;
var TALKTARGET_MEGAPHONE = 4;
var TALKTARGET_AFREECATV = 5;
var TALKTARGET_GROUPTALK = 6;
var TALKTARGET_CHARACTER = 7;
var talkTargetEnabled = [true,true,true,true,true,true,true,true];
var tabDataList = [{no:42}];
var selectedTalkTargetTabIndex = 0;
var selectedTalkTarget = TALKTARGET_CHANNEL;
var g_currentCharacterChatRoomID = 9;
var ChatPanelEmoticons = false;
var HELP = 0;
var panel = {Tooltip_ChatMode:{t_Str:{text:"help"}}};
var mockCalls = [];
var mockFormats = [];
var mockEnters = 0;
var mockSubmitsFinished = 0;
var mockLastSubmitMs = 0;
var mockLastDraft = "";
function replace(s,a,b) { return s.split(a).join(b); }
function eraseHeroesMLTag(s) { return s; }
function feature_isEnable(key) { return key == "zhCN"; }
function indexOfSpace(s) { return s.indexOf(" "); }
function isHelpTxt(s) { return s == "help"; }
function addMessage() {}
function updateAll() {}
function clearChatInput() { inputText.text = ""; }
function setFormatWhisper(name) { mockFormats.push(name); }
function setFormatMegaphone() {}
// Frame strings at the ExternalInterface boundary so all-space text survives XML parsing.
function fixtureCommand(target,payload) { mockCalls.push([target,"[" + payload + "]"]); }
function fixtureSetMessage(channel,framed)
{
   selectedTalkTarget = channel;
   inputText.text = framed.substring(1,framed.length - 1);
   mockCalls = [];
   mockFormats = [];
   return "[" + inputText.text + "]";
}
function fixtureState()
{
   return {calls:mockCalls,formats:mockFormats,input:inputText.text,draft:"[" + mockLastDraft + "]",enters:mockEnters,finished:mockSubmitsFinished,lastMs:mockLastSubmitMs,words:offlineWords.length};
}
_root.createTextField("inputText",1,16,20,600,28);
inputText.type = "input";
inputText.border = true;
var fixtureKeys = {};
fixtureKeys.onKeyDown = function()
{
   if(Key.getCode() == Key.ENTER && Selection.getFocus() == "_level0.inputText")
   {
      mockEnters++;
      mockLastDraft = inputText.text;
      mockCalls = [];
      mockFormats = [];
      var start = getTimer();
      sendChatMessage();
      mockLastSubmitMs = getTimer() - start;
      mockSubmitsFinished++;
   }
};
Key.addListener(fixtureKeys);
flash.external.ExternalInterface.addCallback("fixtureSetMessage",_root,fixtureSetMessage);
flash.external.ExternalInterface.addCallback("fixtureState",_root,fixtureState);
