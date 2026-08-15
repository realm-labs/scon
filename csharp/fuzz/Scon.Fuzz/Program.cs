using System.Text;
using RealmLabs.Scon;
using SharpFuzz;

var target = args.Length > 0 ? args[0] : "parse";
var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

Fuzzer.Run(stream =>
{
    using var memory = new MemoryStream();
    stream.CopyTo(memory);

    string source;
    try
    {
        source = utf8.GetString(memory.ToArray());
    }
    catch (DecoderFallbackException)
    {
        return;
    }

    switch (target)
    {
        case "parse":
            Parse(source);
            break;
        default:
            throw new ArgumentException($"unknown fuzz target: {target}");
    }
});

static void Parse(string source)
{
    try
    {
        Scon.ParseString(source);
    }
    catch (SconException)
    {
        // Expected syntax and semantic errors are not fuzz failures.
    }
}
