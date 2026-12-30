// Read the actual CREATEPROCESS_MANIFEST_RESOURCE_ID from the packaged
// executable as data. A loose XML file next to the executable is not enough.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Xml;

public static class NeonManifestCheck
{
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryEx(string path, IntPtr file, uint flags);
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    static extern IntPtr FindResource(IntPtr module, IntPtr id, IntPtr type);
    [DllImport("kernel32")]
    static extern uint SizeofResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32")]
    static extern IntPtr LoadResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32")]
    static extern IntPtr LockResource(IntPtr handle);
    [DllImport("kernel32")]
    static extern bool FreeLibrary(IntPtr module);

    public static void Verify(string path)
    {
        IntPtr module = LoadLibraryEx(Path.GetFullPath(path), IntPtr.Zero, 2);
        if (module == IntPtr.Zero) throw new InvalidDataException("Unable to read the application");
        try {
            IntPtr resource = FindResource(module, new IntPtr(1), new IntPtr(24));
            if (resource == IntPtr.Zero) throw new InvalidDataException("No embedded application manifest");
            uint length = SizeofResource(module, resource);
            IntPtr data = LockResource(LoadResource(module, resource));
            if (data == IntPtr.Zero || length == 0 || length > 65536)
                throw new InvalidDataException("Invalid manifest data");
            byte[] bytes = new byte[length];
            Marshal.Copy(data, bytes, 0, bytes.Length);
            var xml = new XmlDocument { XmlResolver = null };
            xml.LoadXml(Encoding.UTF8.GetString(bytes).TrimStart('\uFEFF'));
            var ns = new XmlNamespaceManager(xml.NameTable);
            ns.AddNamespace("c", "urn:schemas-microsoft-com:compatibility.v1");
            if (xml.SelectSingleNode("/*/c:compatibility/c:application/c:supportedOS[@Id='{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}']", ns) == null)
                throw new InvalidDataException("Missing Windows 10/11 compatibility for layered child windows");
        } finally {
            FreeLibrary(module);
        }
    }
}
