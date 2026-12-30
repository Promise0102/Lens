// Standalone .NET Framework 4.8 regression harness. Compile only this file
// and src/CardValues.cs, with a reference to System.Web.Extensions.dll.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Text;
using System.Web.Script.Serialization;
using Fields = System.Collections.Generic.Dictionary<string, object>;

namespace UdxDesktop
{
    internal static class CardValuesTest
    {
        const string Info = "{\"thermal_temp\":\"39.04 ℃\",\"network_type\":\"4G\",\"network_band\":\"B3\"}";
        const string Radio = "{\"Code\":0,\"Data\":{\"network_type\":\"5G SA\",\"band\":\"n78\"}}";
        const string First = "{\"id\":1,\"timestamp\":1767247200,\"sender\":\"old\",\"content\":\"one\"}";
        const string Second = "{\"id\":\"2\",\"timestamp\":\"1767247210000\",\"sender\":\"second\",\"content\":\"two\"}";
        const string Third = "{\"id\":3,\"timestamp\":1767247220,\"sender\":\"third\",\"content\":\"three\"}";
        const string Fourth = "{\"id\":4,\"timestamp\":1767247220,\"sender\":\"fourth\",\"content\":\"four\"}";
        const string Fifth = "{\"id\":5,\"timestamp\":\"2026-01-01T06:00:30Z\",\"sender\":\"new\",\"content\":\"five\"}";
        const string Initial = "[" + Second + "," + First + "," + Fourth + "," + Third + "]";
        const string Updated = "[" + Fourth + "," + Fifth + "," + Second + "," + Third + "]";
        static readonly JavaScriptSerializer Json = new JavaScriptSerializer();
        static int checks;
        static void Expect(bool ok, string code)
        {
            if (!ok) throw new InvalidOperationException("Failed: " + code);
            ++checks;
        }
        static Fields Data(CardValues data) { return (Fields)Json.DeserializeObject(data.Packet(true)); }
        static IList Messages(Fields packet) { return (IList)packet["messages"]; }
        static Fields Row(Fields packet, int n) { return (Fields)Messages(packet)[n]; }

        public static void Main()
        {
            var now = DateTimeOffset.FromUnixTimeSeconds(1767247300);
            var card = new CardValues(delegate { return now; });
            Expect((string)Data(card)["status"] == "offline" && card.Marks() == "[]", "empty");
            card.Update(Info, Radio, Initial);
            var p = Data(card);
            Expect(p.Count == 6 && (string)p["status"] == "ok" && (bool)p["demo"], "schema");
            Expect((string)p["temp"] == "39 °C" && (string)p["network"] == "5G SA" && (string)p["band"] == "n78", "metrics");
            Expect(Messages(p).Count == 3 && (string)Row(p, 0)["sender"] == "fourth" &&
                (string)Row(p, 1)["sender"] == "third" && (string)Row(p, 2)["sender"] == "second", "time then id");
            Expect(!(bool)Row(p, 0)["fresh"] && card.Marks() == "[]", "baseline");
            card.Update(Info, Radio, "[" + First + "," + Third + "," + Second + "]");
            Expect(card.Marks() == "[]", "deleting a row only exposes old mail");
            card.Update(Info, Radio, Updated);
            p = Data(card);
            var marks = (IList)Json.DeserializeObject(card.Marks());
            Expect(marks.Count == 1 && ((Fields)marks[0]).Count == 3 &&
                (string)((Fields)marks[0])["sender"] == "new", "only 3 mark fields");
            Expect((bool)Row(p, 0)["fresh"] && !(bool)Row(p, 1)["fresh"], "ISO arrival only");
            now = now.AddSeconds(89);
            card.Update(Info, Radio, Updated);
            Expect((bool)Row(Data(card), 0)["fresh"], "still marked at 89s");
            now = now.AddSeconds(1);
            Expect(card.Marks() == "[]" && !(bool)Row(Data(card), 0)["fresh"], "expires at 90s without polling");
            card.Update(null, null, Updated);
            p = Data(card);
            Expect((string)p["status"] == "partial" && (string)p["network"] == "" &&
                (string)p["band"] == "" && (string)p["temp"] == "", "no stale metrics");
            card.Update(Info, null, null);
            p = Data(card);
            Expect((string)p["status"] == "partial" && (string)p["network"] == "4G" &&
                (string)p["band"] == "B3" && Messages(p).Count == 0 && card.Marks() == "[]", "no stale SMS");
            card.Update("{", "bad", "[" + First + ",");
            Expect((string)Data(card)["status"] == "offline", "broken inputs");
            card.Update("{\"thermal_temp\":-1}", "{\"data\":{\"network_type\":\"unknown\",\"band\":\"N/A\"}}", "[]");
            p = Data(card);
            Expect((string)p["status"] == "partial" && (string)p["temp"] == "" && (string)p["band"] == "", "placeholder values");
            card.Clear();
            card.Update(Info, Radio, Updated);
            Expect(card.Marks() == "[]" && !card.Packet(false).Contains("\"demo\":true"), "new session baseline");
            card.Clear();
            card.Update(Info, Radio, "[" + Third + "]");
            card.Update(Info, Radio, "[" + Fourth + "," + Third + "]");
            Expect((bool)Row(Data(card), 0)["fresh"], "new id at same timestamp");
            card.Clear();
            card.Update(Info, Radio, "[]");
            string longBody = new string('a', 118) + "\ud83d\ude03" + "tail";
            var sample = new[] { new { timestamp = "2026-01-01T06:05:00", sender = "  <a>\n  b\t\u202ec  ",
                content = longBody, extras = new[] { "comma,quote\"end", "][}{", @"\" } } };
            card.Update(Info, Radio, Json.Serialize(sample));
            p = Data(card);
            Expect((string)Row(p, 0)["sender"] == "＜a＞ b c" && (bool)Row(p, 0)["fresh"], "clean text, escaped delimiters");
            Expect((string)Row(p, 0)["text"] == new string('a', 118) + "…", "no split surrogate");
            Expect(Row(p, 0).Count == 4 && Encoding.UTF8.GetByteCount(card.Packet(false)) < 16384, "pipe schema and size");
            card.Clear();
            Expect((string)Data(card)["status"] == "offline" && card.Marks() == "[]" && Messages(Data(card)).Count == 0, "clear");
            Console.WriteLine("PASS {0} synthetic CardValues checks", checks);
        }
    }
}
