// Build-time vector artwork for the installer and shortcuts.
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Collections.Generic;

public static class NeonArt {
    static Color C(string hex) { return ColorTranslator.FromHtml("#" + hex); }
    static void Logo(Graphics g) {
        int[] heights = { 66, 122, 94, 160, 62 };
        string[] colors = { "93b5ff", "a99aff", "c787fa", "e76bed", "ff59b8" };
        for (int i = 0; i < heights.Length; ++i)
            using (var p = new Pen(C(colors[i]), 23)) {
                p.StartCap = p.EndCap = LineCap.Round;
                int x = 56 + 36 * i, h = heights[i] / 2;
                g.DrawLine(p, x, 128 - h, x, 128 + h);
            }
    }
    static byte[] Icon(int size) {
        using (var bmp = new Bitmap(size, size))
        using (var g = Graphics.FromImage(bmp))
        using (var bg = new LinearGradientBrush(new Rectangle(0,0,256,256), C("37214f"), C("100c20"), 65))
        using (var path = new GraphicsPath())
        using (var stream = new MemoryStream()) {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.ScaleTransform(size/256f, size/256f);
            path.AddArc(4,4,108,108,180,90);
            path.AddArc(144,4,108,108,270,90);
            path.AddArc(144,144,108,108,0,90);
            path.AddArc(4,144,108,108,90,90);
            path.CloseFigure();
            g.FillPath(bg,path);
            using (var p = new Pen(C("ad88ff"), 5)) g.DrawPath(p,path);
            Logo(g);
            bmp.Save(stream,ImageFormat.Png);
            return stream.ToArray();
        }
    }
    static void City(string path) {
        using (var bmp = new Bitmap(656,1256))
        using (var g = Graphics.FromImage(bmp))
        using (var sky = new LinearGradientBrush(new Rectangle(0,0,656,960), C("100d20"), C("833574"),90))
        using (var moon = new LinearGradientBrush(new Rectangle(0,475,656,391), C("f9e4ff"), C("ff329b"),90))
        using (var title = new Font("Segoe UI",83, FontStyle.Bold,GraphicsUnit.Pixel))
        using (var small = new Font("Segoe UI",25, FontStyle.Regular,GraphicsUnit.Pixel))
        using (var muted = new SolidBrush(C("cfbdec"))) {
            var rnd = new Random(73);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            g.FillRectangle(sky,0,0,656,960);
            for (int i=0; i<435; ++i) {
                int x = rnd.Next(656), y = rnd.Next(260,960);
                g.FillEllipse(i%5==0 ? Brushes.White : muted, x, y, i%3+1, i%3+1);
            }
            g.FillEllipse(moon,134,476,388,388);
            for(int y=596, n=2; y<864; y+=26,n+=2) g.FillRectangle(sky,121,y,420,n);
            for(int i=0; i<4; i++) {
                using (var brush = new SolidBrush(C(new[]{"542d64","332152","201637","110d20"}[i]))) {
                    for(int x=-5; x<656; ) {
                        int w = rnd.Next(27,82), y = rnd.Next(676,834)+i*54;
                        if(x<85 || x>526) y-=130;
                        if(rnd.Next(3)==0) g.FillRectangle(brush,x+w/2,y-87,3,102);
                        g.FillRectangle(brush,x,y,w,1256-y);
                        for (int j=x+6; j<x+w-7; j+=12)
                            for (int k=y+8; k<1060; k+=14)
                                if(rnd.Next(6)==0) g.FillRectangle(rnd.Next(2)==0?muted:Brushes.HotPink,j,k,6,3);
                        x+=w-1;
                    }
                }
            }
            g.TranslateTransform(272,60);
            g.ScaleTransform(.44f,.44f);
            Logo(g);
            g.ResetTransform();
            var center = new StringFormat { Alignment = StringAlignment.Center };
            g.DrawString("Neon Tokyo",title,Brushes.White,328,168,center);
            g.DrawString("W I N D O W S    1 1     /     x 6 4",small,muted,328,1134,center);
            bmp.Save(path,ImageFormat.Png);
        }
    }
    public static void Generate(string root) {
        Directory.CreateDirectory(root);
        City(Path.Combine(root,"night.png"));
        File.WriteAllBytes(Path.Combine(root,"logo.png"),Icon(256));
        int[] sizes = {16,20,24,32,40,48,64,96,128,256};
        using (var w = new BinaryWriter(File.Create(Path.Combine(root,"Neon.ico")))) {
            var icons = new List<byte[]>();
            w.Write((short)0); w.Write((short)1); w.Write((short)sizes.Length);
            int offset = 6 + 16 * sizes.Length;
            foreach (var size in sizes) {
                byte[] data = Icon(size);
                icons.Add(data);
                w.Write((byte)size); w.Write((byte)size); w.Write((short)0);
                w.Write((short)1); w.Write((short)32); w.Write(data.Length); w.Write(offset);
                offset += data.Length;
            }
            foreach (var data in icons) w.Write(data);
        }
    }
}
