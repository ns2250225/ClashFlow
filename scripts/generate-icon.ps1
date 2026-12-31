$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$AssetsDir = Join-Path $RepoRoot "assets"
New-Item -ItemType Directory -Force -Path $AssetsDir | Out-Null

Add-Type -AssemblyName System.Drawing

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;

public static class IconMaker {
    private static GraphicsPath RoundedRect(float x, float y, float w, float h, float r) {
        var path = new GraphicsPath();
        float d = r * 2f;
        path.AddArc(x, y, d, d, 180, 90);
        path.AddArc(x + w - d, y, d, d, 270, 90);
        path.AddArc(x + w - d, y + h - d, d, d, 0, 90);
        path.AddArc(x, y + h - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }

    public static Bitmap RenderIcon(int size) {
        // Render at 4x supersampling on a 512px virtual canvas, then high-quality downsample
        int canvas = Math.Max(512, size * 2);
        using (var hi = new Bitmap(canvas, canvas, PixelFormat.Format32bppArgb))
        using (var g = Graphics.FromImage(hi)) {
            g.SmoothingMode = SmoothingMode.HighQuality;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.Clear(Color.Transparent);

            float s = canvas / 512f;
            var ink = Color.FromArgb(255, 0x1A, 0x1A, 0x1A);
            var berry = Color.FromArgb(255, 0xFF, 0x8F, 0xAB);
            var berryLight = Color.FromArgb(255, 0xFF, 0xB3, 0xC6);
            var mint = Color.FromArgb(255, 0x80, 0xED, 0x99);
            var butter = Color.FromArgb(255, 0xFF, 0xD1, 0x66);
            var sky = Color.FromArgb(255, 0xA0, 0xC4, 0xFF);
            var paper = Color.FromArgb(255, 0xFF, 0xFD, 0xF5);

            // 1. Neo-Brutalist hard offset drop shadow (bottom-right)
            using (var shadowPath = RoundedRect(52f * s, 52f * s, 424f * s, 424f * s, 118f * s))
            using (var inkBrush = new SolidBrush(ink)) {
                g.FillPath(inkBrush, shadowPath);
            }

            // 2. Main Strawberry Pink squircle body
            using (var bodyPath = RoundedRect(28f * s, 28f * s, 424f * s, 424f * s, 118f * s))
            using (var bodyBrush = new SolidBrush(berry))
            using (var borderPen = new Pen(ink, 26f * s) { LineJoin = LineJoin.Round }) {
                g.FillPath(bodyBrush, bodyPath);

                // Playful subtle highlight arc inside top-left
                g.SetClip(bodyPath);
                using (var hiBrush = new SolidBrush(berryLight)) {
                    g.FillEllipse(hiBrush, -20f * s, -30f * s, 290f * s, 210f * s);
                }
                g.ResetClip();

                g.DrawPath(borderPen, bodyPath);
            }

            // 3. Cute Neo-Brutalist Network Hub glyph centered at (240, 240)
            float cx = 240f * s;
            float cy = 240f * s;
            float arm = 122f * s;

            // Thick connector arms
            using (var armPen = new Pen(ink, 24f * s) { StartCap = LineCap.Round, EndCap = LineCap.Round }) {
                g.DrawLine(armPen, cx, cy - arm, cx, cy + arm);
                g.DrawLine(armPen, cx - arm, cy, cx + arm, cy);
            }

            // Outer 4 satellite nodes with pastel fills + thick ink borders
            Action<float, float, float, Color> drawNode = (nx, ny, r, fillColor) => {
                using (var fill = new SolidBrush(fillColor))
                using (var pen = new Pen(ink, 18f * s)) {
                    g.FillEllipse(fill, nx - r, ny - r, r * 2f, r * 2f);
                    g.DrawEllipse(pen, nx - r, ny - r, r * 2f, r * 2f);
                }
            };

            float satR = 34f * s;
            drawNode(cx, cy - arm, satR, mint);      // Top: Mint
            drawNode(cx + arm, cy, satR, butter);    // Right: Butter
            drawNode(cx, cy + arm, satR, sky);       // Bottom: Sky
            drawNode(cx - arm, cy, satR, paper);     // Left: Cream Paper

            // Central Hub Node (Cream Paper with bold Ink core dot)
            float centerR = 48f * s;
            drawNode(cx, cy, centerR, paper);
            using (var coreBrush = new SolidBrush(ink)) {
                float dotR = 18f * s;
                g.FillEllipse(coreBrush, cx - dotR, cy - dotR, dotR * 2f, dotR * 2f);
            }

            if (size == canvas) {
                return (Bitmap)hi.Clone();
            }

            var dst = new Bitmap(size, size, PixelFormat.Format32bppArgb);
            using (var gd = Graphics.FromImage(dst)) {
                gd.InterpolationMode = InterpolationMode.HighQualityBicubic;
                gd.SmoothingMode = SmoothingMode.HighQuality;
                gd.PixelOffsetMode = PixelOffsetMode.HighQuality;
                gd.Clear(Color.Transparent);
                gd.DrawImage(hi, 0, 0, size, size);
            }
            return dst;
        }
    }

    public static void WriteIco(string icoPath, int[] sizes) {
        var pngBlobs = new List<byte[]>();
        foreach (int sz in sizes) {
            using (var bmp = RenderIcon(sz))
            using (var ms = new MemoryStream()) {
                bmp.Save(ms, ImageFormat.Png);
                pngBlobs.Add(ms.ToArray());
            }
        }

        using (var fs = new FileStream(icoPath, FileMode.Create, FileAccess.Write))
        using (var bw = new BinaryWriter(fs)) {
            // ICONDIR header
            bw.Write((ushort)0);               // Reserved
            bw.Write((ushort)1);               // Type: 1 = ICO
            bw.Write((ushort)sizes.Length);    // Count

            int offset = 6 + 16 * sizes.Length;
            for (int i = 0; i < sizes.Length; i++) {
                int sz = sizes[i];
                byte dim = (sz >= 256) ? (byte)0 : (byte)sz;
                bw.Write(dim);                 // Width
                bw.Write(dim);                 // Height
                bw.Write((byte)0);             // Color count
                bw.Write((byte)0);             // Reserved
                bw.Write((ushort)1);           // Planes
                bw.Write((ushort)32);          // BitCount
                bw.Write((uint)pngBlobs[i].Length);
                bw.Write((uint)offset);
                offset += pngBlobs[i].Length;
            }

            foreach (var blob in pngBlobs) {
                bw.Write(blob);
            }
        }
    }
}
"@

$pngPath = Join-Path $AssetsDir "app_icon.png"
$icoPath = Join-Path $AssetsDir "app_icon.ico"

$bmp512 = [IconMaker]::RenderIcon(512)
$bmp512.Save($pngPath, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp512.Dispose()

[IconMaker]::WriteIco($icoPath, @(16, 24, 32, 48, 64, 128, 256))

Write-Host "Generated icon assets:" -ForegroundColor Green
Get-ChildItem $AssetsDir | Select-Object FullName, Length
