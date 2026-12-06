using System;
using System.Collections.Generic;
using System.IO;
using System.Web.Script.Serialization;

internal sealed class DraftWordFilter
{
    const string Ignored = "`~!@#$%^&*()-_=+\\|[{]};:'\",<.>/? ";
    sealed class Node
    {
        public Dictionary<char, Node> Children;
        public bool End;
    }

    internal sealed class Result
    {
        public readonly string Original, Masked;
        public readonly bool[] OriginalMarks, MaskedMarks;
        public readonly bool HasMatches;

        internal Result(string original, string masked, bool[] originalMarks, bool[] maskedMarks, bool hasMatches)
        {
            Original = original;
            Masked = masked;
            OriginalMarks = originalMarks;
            MaskedMarks = maskedMarks;
            HasMatches = hasMatches;
        }

        public string SendText(bool allowMasking)
        {
            return allowMasking ? Masked : HasMatches ? null : Original;
        }
    }

    readonly Node root = new Node();

    internal DraftWordFilter(IEnumerable<string> words)
    {
        foreach (string word in words) {
            if (string.IsNullOrEmpty(word)) continue;
            var node = root;
            foreach (char c in word) {
                if (Ignored.IndexOf(c) >= 0) continue;
                if (node.Children == null) node.Children = new Dictionary<char, Node>();
                char key = Fold(c);
                Node next;
                if (!node.Children.TryGetValue(key, out next)) node.Children.Add(key, next = new Node());
                node = next;
            }
            if (node != root) node.End = true;
        }
    }

    public static DraftWordFilter LoadLocal()
    {
        var path = Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "..", "..", "data", "words-zh-cn.js"));
        string source = File.ReadAllText(path).TrimEnd();
        const string assignment = "window.HEROES_WORDS_ZH_CN = ";
        int start = source.IndexOf(assignment, StringComparison.Ordinal);
        if (start < 0 || !source.EndsWith("];", StringComparison.Ordinal))
            throw new InvalidDataException("无法读取本地禁用词表。");
        start += assignment.Length;
        var parser = new JavaScriptSerializer { MaxJsonLength = int.MaxValue };
        var words = parser.Deserialize<string[]>(source.Substring(start, source.Length - start - 1));
        if (words == null || words.Length == 0) throw new InvalidDataException("本地禁用词表为空。");
        return new DraftWordFilter(words);
    }

    static char Fold(char c) { return c >= 'A' && c <= 'Z' ? (char)(c + ('a' - 'A')) : c; }

    public Result Analyze(string original)
    {
        var output = original.ToCharArray();
        var marks = new bool[output.Length];
        bool[] originalMarks = null;
        var offsets = new int[output.Length];
        var normalized = new char[output.Length];
        bool any = false;
        // Masking can join previously separate matchable characters, since '*' is
        // ignored by the local matcher. Each pass removes at least one character.
        while (true) {
            int length = 0;
            for (int i = 0; i < output.Length; ++i) {
                if (Ignored.IndexOf(output[i]) >= 0) continue;
                offsets[length] = i;
                normalized[length++] = Fold(output[i]);
            }
            bool changed = false;
            for (int start = 0; start < length; ++start) {
                Node node = root;
                int end = -1;
                for (int i = start; i < length; ++i) {
                    if (node.Children == null || !node.Children.TryGetValue(normalized[i], out node)) break;
                    if (node.End) end = i;
                }
                for (int i = start; i <= end; ++i) {
                    int offset = offsets[i];
                    output[offset] = '*';
                    marks[offset] = true;
                    changed = true;
                }
            }
            if (!changed) break;
            if (!any) originalMarks = (bool[])marks.Clone();
            any = true;
        }
        return new Result(original, new string(output), originalMarks ?? marks, marks, any);
    }

    public static bool Check()
    {
        var fixture = new DraftWordFilter(new[] { "abc", "cd", "x", "ew", "..." });
        var hit = fixture.Analyze("ok A.bCD E-xW");
        return hit.HasMatches && hit.SendText(false) == null && hit.SendText(true) == "ok *.*** *-**" &&
            !hit.MaskedMarks[4] && hit.OriginalMarks[3] && hit.OriginalMarks[7] &&
            !hit.OriginalMarks[9] && hit.MaskedMarks[9] &&
            fixture.Analyze("hello").SendText(false) == "hello" && fixture.Analyze("...").SendText(true) == "..." &&
            LoadLocal().Analyze("\u4e60\u60ef").SendText(true) == "*\u60ef";
    }
}
