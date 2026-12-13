using System;
using System.IO;
using System.Reflection;

namespace TaskbarStudio
{
    internal static class MafiumBrand
    {
        // Default Mafium brand palette and embedded app icon.
        internal static readonly Tuple<string, string>[] Colors = {
            Tuple.Create("Vermilion", "#DF2B68"), Tuple.Create("Cobalt violet", "#8D6BE6"),
            Tuple.Create("Deep vermilion", "#B3154D"), Tuple.Create("Deep violet", "#5C3AB8"),
            Tuple.Create("Charcoal", "#131216"), Tuple.Create("Alabaster", "#F7F5F6")
        };

        internal static Stream OpenIcon()
        {
            return Assembly.GetExecutingAssembly().GetManifestResourceStream("Mafium.ico");
        }
    }
}
