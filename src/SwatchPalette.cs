using System;
using System.Globalization;
using System.Text;

namespace TaskbarStudio
{
    internal sealed class SwatchPalette
    {
        private readonly int[] colors = new int[MafiumBrand.Colors.Length];
        // Slot indexes from least to most recently used. The swatches stay in place.
        private readonly int[] order = new int[MafiumBrand.Colors.Length];

        internal SwatchPalette() { Reset(); }
        internal int Count { get { return colors.Length; } }
        internal int this[int index] { get { return colors[index]; } }

        private void Reset()
        {
            for (int i = 0; i < Count; i++)
            {
                colors[i] = int.Parse(MafiumBrand.Colors[i].Item2.Substring(1),
                    NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture);
                order[i] = i;
            }
        }

        internal bool Remember(int rgb, params int[] protectedColors)
        {
            if (rgb < 0 || rgb > 0xFFFFFF) return false;
            int slot = Array.IndexOf(colors, rgb);
            int position;
            if (slot >= 0)
            {
                position = Array.IndexOf(order, slot);
                if (position == Count - 1) return false;
            }
            else
            {
                position = 0;
                while (position < Count && protectedColors != null
                    && Array.IndexOf(protectedColors, colors[order[position]]) >= 0)
                    position++;
                if (position == Count) return false;
                slot = order[position];
                colors[slot] = rgb;
            }
            Array.Copy(order, position + 1, order, position, Count - position - 1);
            order[Count - 1] = slot;
            return true;
        }

        // Six RGB hex values in display order followed by the slot order.
        internal string Serialize()
        {
            var result = new StringBuilder();
            for (int i = 0; i < Count; i++)
                result.Append(colors[i].ToString("X6", CultureInfo.InvariantCulture)).Append(',');
            foreach (int slot in order) result.Append((char)('0' + slot));
            return result.ToString();
        }

        internal void Load(string serialized)
        {
            Reset();
            if (serialized == null || serialized.Length != Count * 8 || serialized.IndexOf('\0') >= 0) return;
            string[] parts = serialized.Split(',');
            if (parts.Length != Count + 1 || parts[Count].Length != Count) return;
            var values = new int[Count];
            var slots = new int[Count];
            for (int i = 0; i < Count; i++)
            {
                if (parts[i].Length != 6 || !int.TryParse(parts[i], NumberStyles.AllowHexSpecifier,
                    CultureInfo.InvariantCulture, out values[i]) || Array.IndexOf(values, values[i], 0, i) >= 0)
                    return;
                slots[i] = parts[Count][i] - '0';
                if (slots[i] < 0 || slots[i] >= Count || Array.IndexOf(slots, slots[i], 0, i) >= 0) return;
            }
            values.CopyTo(colors, 0);
            slots.CopyTo(order, 0);
        }
    }
}
