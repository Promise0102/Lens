using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using Fields = System.Collections.Generic.Dictionary<string, object>;

namespace UdxDesktop
{
    // Session-local, bounded state. Only the three visible previews survive Update.
    internal sealed class CardValues
    {
        const int MaxJson = 8 * 1024 * 1024;
        const int MaxRow = 256 * 1024;
        const int Limit = 3;
        static readonly CultureInfo Invariant = CultureInfo.InvariantCulture;
        readonly Func<DateTimeOffset> clock;
        readonly object gate = new object();
        readonly JavaScriptSerializer output = new JavaScriptSerializer();
        int generation;
        string network = "", band = "", temperature = "";
        bool hasInbox, baseline;
        long highWater, highestId;
        Row[] recent = new Row[Limit];

        sealed class Row
        {
            internal long At, Id, Until;
            internal string Sender, Text;
            internal bool Same(Row other)
            {
                return other != null && At == other.At && Id == other.Id &&
                       Sender == other.Sender && Text == other.Text;
            }
        }

        public CardValues() : this(delegate { return DateTimeOffset.UtcNow; }) { }
        internal CardValues(Func<DateTimeOffset> now) { clock = now; }

        public void Clear()
        {
            lock (gate)
            {
                ++generation;
                network = band = temperature = "";
                hasInbox = baseline = false;
                highWater = highestId = 0;
                Array.Clear(recent, 0, recent.Length);
            }
        }

        static object Value(Fields row, string key)
        {
            object value;
            return row != null && row.TryGetValue(key, out value) ? value : null;
        }

        static string Scalar(object value)
        {
            if (value is string) return (string)value;
            if (value is int || value is long || value is decimal || value is double)
                return Convert.ToString(value, Invariant);
            return "";
        }

        // Mirror navigation.js preview normalization, including its UTF-16 limit.
        static string Plain(object value, int max)
        {
            var text = new StringBuilder(max + 2);
            bool space = false;
            foreach (char c in Scalar(value))
            {
                if (c < ' ' || (c >= 0x7f && c <= 0x9f) || Char.IsWhiteSpace(c) || c == 0xfeff ||
                    (c >= 0x202a && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069))
                {
                    space = text.Length != 0;
                    continue;
                }
                if (space) { text.Append(' '); space = false; }
                text.Append(c == '<' ? '＜' : c == '>' ? '＞' : c);
                if (text.Length <= max) continue;
                text.Length = max - 1;
                if (Char.IsHighSurrogate(text[text.Length - 1])) --text.Length;
                text.Append('…');
                break;
            }
            return text.ToString();
        }

        static string Metric(object value)
        {
            string label = Plain(value, 24);
            return label == "-" || label == "--" || label == "?" ||
                   String.Equals(label, "n/a", StringComparison.OrdinalIgnoreCase) ||
                   String.Equals(label, "unknown", StringComparison.OrdinalIgnoreCase) ? "" : label;
        }

        static string Temperature(object value)
        {
            var match = Regex.Match(Plain(value, 32), @"^(-?[0-9]+(?:\.[0-9]+)?) *(?:° *[Cc]|℃|[Cc])?$");
            decimal degrees;
            if (!match.Success || !Decimal.TryParse(match.Groups[1].Value, NumberStyles.AllowLeadingSign |
                NumberStyles.AllowDecimalPoint, Invariant, out degrees) || degrees == -1m) return "";
            return Decimal.Round(degrees, 1, MidpointRounding.AwayFromZero).ToString("0.#", Invariant) + " °C";
        }

        static bool Timestamp(object value, out long milliseconds)
        {
            milliseconds = 0;
            string text = Scalar(value);
            if (text.Length == 0 || text.Length > 64) return false;
            long n;
            if (Int64.TryParse(text, NumberStyles.None, Invariant, out n))
            {
                if (n <= 0) return false;
                milliseconds = n < 1000000000000L ? n * 1000 : n;
                return milliseconds <= 253402300799999L;
            }
            DateTimeOffset date;
            if (text.Length < 10 || !DateTimeOffset.TryParse(text, Invariant,
                DateTimeStyles.AllowWhiteSpaces | DateTimeStyles.AssumeLocal, out date)) return false;
            milliseconds = date.ToUnixTimeMilliseconds();
            return true;
        }

        static Fields ObjectFrom(JavaScriptSerializer parser, string json)
        {
            if (String.IsNullOrWhiteSpace(json) || json.Length > MaxJson) return null;
            try { return parser.DeserializeObject(json) as Fields; }
            catch (Exception) { return null; }
        }

        static void Add(Fields raw, Row[] top, ref long highest)
        {
            long at, id;
            if (!Timestamp(Value(raw, "timestamp"), out at)) return;
            Int64.TryParse(Scalar(Value(raw, "id")), NumberStyles.Integer, Invariant, out id);
            highest = Math.Max(highest, id);
            int pos = 0;
            while (pos < Limit && top[pos] != null && (top[pos].At > at ||
                   (top[pos].At == at && top[pos].Id >= id))) ++pos;
            if (pos == Limit) return;
            for (int i = Limit - 1; i > pos; --i) top[i] = top[i - 1];
            top[pos] = new Row { At = at, Id = id, Sender = Plain(Value(raw, "sender"), 48),
                                 Text = Plain(Value(raw, "content"), 120) };
        }

        // Split only at array-level separators. The framework JSON parser handles
        // escapes and validation, one item at a time instead of building a full inbox.
        static bool Inbox(JavaScriptSerializer parser, string json, Row[] top, out long highest)
        {
            highest = 0;
            if (String.IsNullOrEmpty(json) || json.Length > MaxJson) return false;
            int i = 0;
            while (i < json.Length && Char.IsWhiteSpace(json[i])) ++i;
            if (i == json.Length || json[i++] != '[') return false;
            while (i < json.Length && Char.IsWhiteSpace(json[i])) ++i;
            if (i == json.Length) return false;
            if (json[i] != ']')
            {
                for (;;)
                {
                    int start = i, depth = 0;
                    bool quoted = false;
                    for (; i < json.Length; ++i)
                    {
                        char c = json[i];
                        if (quoted)
                        {
                            if (c == '\\') ++i;
                            else if (c == '"') quoted = false;
                        }
                        else if (c == '"') quoted = true;
                        else if (depth == 0 && (c == ',' || c == ']')) break;
                        else if (c == '[' || c == '{') { if (++depth > 12) return false; }
                        else if (c == ']' || c == '}') { if (--depth < 0) return false; }
                    }
                    if (i >= json.Length || i <= start || i - start > MaxRow) return false;
                    string part = json.Substring(start, i - start);
                    if (String.IsNullOrWhiteSpace(part)) return false;
                    try { Add(parser.DeserializeObject(part) as Fields, top, ref highest); }
                    catch (Exception) { return false; }
                    if (json[i] == ']') break;
                    ++i;
                }
            }
            ++i;
            while (i < json.Length && Char.IsWhiteSpace(json[i])) ++i;
            return i == json.Length;
        }

        public void Update(string infoJson, string radioJson, string inboxJson)
        {
            int revision;
            lock (gate) revision = ++generation;
            var parser = new JavaScriptSerializer { RecursionLimit = 12, MaxJsonLength = MaxJson };
            var info = ObjectFrom(parser, infoJson);
            var radio = ObjectFrom(parser, radioJson);
            var signal = Value(radio, Scalar(Value(radio, "Code")) == "0" ? "Data" : "data") as Fields;
            string mode = Metric(Value(signal, "network_type")), channel = Metric(Value(signal, "band"));
            if (mode.Length == 0) mode = Metric(Value(info, "network_type"));
            if (channel.Length == 0) channel = Metric(Value(info, "network_band"));
            var temp = Temperature(Value(info, "thermal_temp"));
            var top = new Row[Limit];
            long maxId;
            bool valid = Inbox(parser, inboxJson, top, out maxId);
            lock (gate)
            {
                // Clear() or a newer request takes precedence over a slow parse.
                if (revision != generation) return;
                network = mode; band = channel; temperature = temp;
                if (!valid)
                {
                    hasInbox = false;
                    Array.Clear(recent, 0, recent.Length);
                    return;
                }
                long now = clock().ToUnixTimeMilliseconds();
                foreach (var row in top)
                {
                    if (row == null) break;
                    Row previous = null;
                    foreach (var old in recent)
                        if (row.Same(old)) { previous = old; break; }
                    if (previous != null) row.Until = previous.Until;
                    else if (baseline && (row.At > highWater ||
                        (row.At == highWater && (row.Id > highestId || (row.Id == 0 && hasInbox)))))
                        row.Until = now + 90000;
                }
                if (top[0] != null) highWater = Math.Max(highWater, top[0].At);
                highestId = Math.Max(highestId, maxId);
                recent = top;
                baseline = hasInbox = true;
            }
        }

        List<object> Rows(bool onlyFresh)
        {
            var list = new List<object>(Limit);
            var now = clock();
            foreach (var row in recent)
            {
                if (row == null) break;
                bool fresh = row.Until > now.ToUnixTimeMilliseconds();
                if (onlyFresh && !fresh) continue;
                var when = DateTimeOffset.FromUnixTimeMilliseconds(row.At).LocalDateTime;
                var time = when.ToString(when.Date == now.LocalDateTime.Date ? "HH:mm" : "MM/dd HH:mm", Invariant);
                if (onlyFresh) list.Add(new { sender = row.Sender, time, text = row.Text });
                else list.Add(new { sender = row.Sender, time, text = row.Text, fresh });
            }
            return list;
        }

        public string Packet(bool demo)
        {
            lock (gate)
            {
                bool values = network.Length != 0 || band.Length != 0 || temperature.Length != 0;
                string status = hasInbox && network.Length != 0 && band.Length != 0 && temperature.Length != 0
                    ? "ok" : (hasInbox || values ? "partial" : "offline");
                return output.Serialize(new { status, demo, network, band, temp = temperature, messages = Rows(false) });
            }
        }

        public string Marks()
        {
            lock (gate) return output.Serialize(Rows(true));
        }
    }
}
