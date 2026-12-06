// AVM1-compatible subset; also executable in the offline Node test harness.
// The build inserts offlineWords and offlineAliases before these functions.
var offlineRoot;
function offlineNormalize(message)
{
   var ignored = "`~!@#$%^&*()-_=+\\|[{]};:'\",<.>/? ";
   var text = "";
   var offsets = [];
   for(var i = 0; i < message.length; i++)
   {
      var ch = message.charAt(i);
      if(ignored.indexOf(ch) == -1)
      {
         var code = ch.charCodeAt(0);
         text += code >= 65 && code <= 90 ? ch.toLowerCase() : ch;
         offsets.push(i);
      }
   }
   return {text:text,offsets:offsets};
}
function offlineTrie()
{
   if(offlineRoot != undefined)
   {
      return offlineRoot;
   }
   var root = {};
   for(var i = 0; i < offlineWords.length; i++)
   {
      var word = offlineNormalize(offlineWords[i]).text;
      var node = root;
      for(var j = 0; j < word.length; j++)
      {
         var k = "c" + word.charCodeAt(j);
         if(node[k] == undefined)
         {
            node[k] = {};
         }
         node = node[k];
      }
      if(word.length > 0)
      {
         node.word = word;
      }
   }
   offlineRoot = root;
   return root;
}
function offlineRewritePass(message, root, useAliases)
{
   var normalized = offlineNormalize(message);
   var text = normalized.text;
   var offsets = normalized.offsets;
   var result = "";
   var cursor = 0;
   for(var start = 0; start < text.length; start++)
   {
      var node = root;
      var end = -1;
      var key = "";
      for(var i = start; i < text.length; i++)
      {
         node = node["c" + text.charCodeAt(i)];
         if(node == undefined)
         {
            break;
         }
         if(node.word != undefined)
         {
            end = i;
            key = node.word;
         }
      }
      if(end != -1)
      {
         var alias = useAliases ? offlineAliases["k:" + key] : undefined;
         var replacement = alias;
         if(typeof alias != "string" || alias.length == 0)
         {
            replacement = "";
            for(var k = start; k <= end; k++)
            {
               replacement += "*";
            }
         }
         result += message.substring(cursor,offsets[start]) + replacement;
         cursor = offsets[end] + 1;
         start = end;
      }
   }
   return result + message.substring(cursor);
}
function offlineRewriteBody(message)
{
   if(message.charAt(0) == "/")
   {
      return message;
   }
   var root = offlineTrie();
   var result = offlineRewritePass(message,root,true);
   var checked = offlineRewritePass(result,root,false);
   while(checked != result)
   {
      result = checked;
      checked = offlineRewritePass(result,root,false);
   }
   // In particular, do not reject results consisting of '*' or spaces.
   return result;
}
