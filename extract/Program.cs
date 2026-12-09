// Selective extractor for the Dreams PS4 package.
// Uses LibOrbisPkg for PKG/PFS/PFSC parsing, with the PFS new-crypt flag masked:
// this package's image is keyed with the legacy EKPFS derivation despite the flag.
using System.Globalization;
using System.IO.MemoryMappedFiles;
using LibOrbisPkg.PFS;
using LibOrbisPkg.PKG;

namespace DreamsExtract;

internal static class Program
{
    private const ulong NewCryptFlag = 0x2000000000000000UL;

    private static int Main(string[] args)
    {
        if (args.Length == 0) return Usage();
        try
        {
            return args[0] switch
            {
                "info" => Info(args),
                "list" => List(args),
                "extract" => Extract(args, one: false),
                "extract-file" => Extract(args, one: true),
                _ => Usage(),
            };
        }
        catch (Exception e)
        {
            Console.Error.WriteLine($"error: {e.Message}");
            return 1;
        }
    }

    private static int Usage()
    {
        Console.Error.WriteLine("""
            usage:
              DreamsExtract info <pkg>
              DreamsExtract list <pkg> [--include PREFIX]... [--exclude PREFIX]...
              DreamsExtract extract <pkg> <outdir> [--include PREFIX]... [--exclude PREFIX]... [--max-size BYTES]
              DreamsExtract extract-file <pkg> <inner/path> <outfile>
            """);
        return 2;
    }

    private static int Info(string[] args)
    {
        if (args.Length != 2) return Usage();
        using var ctx = PkgContext.Open(args[1]);
        var h = ctx.Pkg.Header;
        Console.WriteLine($"content_id       {h.content_id}");
        Console.WriteLine($"package_size     0x{h.package_size:X} ({h.package_size / (1024.0 * 1024 * 1024):F2} GiB)");
        Console.WriteLine($"entry_count      {h.entry_count}");
        Console.WriteLine($"body_offset      0x{h.body_offset:X}");
        Console.WriteLine($"body_size        0x{h.body_size:X}");
        Console.WriteLine($"pfs_image_offset 0x{h.pfs_image_offset:X}");
        Console.WriteLine($"pfs_image_size   0x{h.pfs_image_size:X}");
        Console.WriteLine($"pfs_flags        0x{h.pfs_flags:X} (effective 0x{(h.pfs_flags & ~NewCryptFlag):X})");
        Console.WriteLine($"ekpfs            {(ctx.Ekpfs is null ? "unavailable" : Convert.ToHexString(ctx.Ekpfs))}");
        return 0;
    }

    private static int List(string[] args)
    {
        if (args.Length < 2) return Usage();
        var filter = Filter.Parse(args, 2);
        using var ctx = PkgContext.Open(args[1]);
        var files = ctx.Inner.GetAllFiles().Where(filter.Accept).OrderBy(f => RelPath(f)).ToList();
        foreach (var f in files)
            Console.WriteLine($"{f.size,12} {RelPath(f)}");
        Console.Error.WriteLine($"{files.Count} files, {files.Sum(f => f.size) / (1024.0 * 1024 * 1024):F2} GiB");
        return 0;
    }

    private static int Extract(string[] args, bool one)
    {
        if (one)
        {
            if (args.Length != 4) return Usage();
            using var ctxOne = PkgContext.Open(args[1]);
            var f = ctxOne.Inner.GetFile(args[2]) ?? throw new FileNotFoundException($"no such inner file: {args[2]}");
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(args[3]))!);
            f.Save(args[3]);
            Console.WriteLine($"{args[2]} -> {args[3]} ({f.size} bytes)");
            return 0;
        }

        if (args.Length < 3) return Usage();
        var filter = Filter.Parse(args, 3);
        var outDir = Path.GetFullPath(args[2]);
        Directory.CreateDirectory(outDir);
        using var ctx = PkgContext.Open(args[1]);
        var files = ctx.Inner.GetAllFiles().Where(filter.Accept).OrderBy(f => RelPath(f)).ToList();
        long total = files.Sum(f => f.size);
        Console.Error.WriteLine($"extracting {files.Count} files, {total / (1024.0 * 1024 * 1024):F2} GiB -> {outDir}");
        long done = 0;
        foreach (var f in files)
        {
            var rel = RelPath(f);
            var dst = Path.Combine(outDir, rel);
            Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
            f.Save(dst);
            done += f.size;
            Console.Error.WriteLine($"  {done * 100.0 / total,6:F1}%  {rel}");
        }
        Console.Error.WriteLine("done");
        return 0;
    }

    private static string RelPath(PfsReader.Node node)
    {
        var parts = new List<string>();
        for (var n = node; n is not null && n.name != "uroot"; n = n.parent)
            parts.Add(n.name);
        parts.Reverse();
        return string.Join('/', parts);
    }

    private sealed class Filter
    {
        private readonly List<string> _include = [];
        private readonly List<string> _exclude = [];
        private long _maxSize = long.MaxValue;

        public static Filter Parse(string[] args, int start)
        {
            var f = new Filter();
            for (var i = start; i < args.Length; i++)
            {
                switch (args[i])
                {
                    case "--include":
                        f._include.Add(args[++i]);
                        break;
                    case "--exclude":
                        f._exclude.Add(args[++i]);
                        break;
                    case "--max-size":
                        f._maxSize = long.Parse(args[++i], CultureInfo.InvariantCulture);
                        break;
                    default:
                        throw new ArgumentException($"unknown option: {args[i]}");
                }
            }
            return f;
        }

        public bool Accept(PfsReader.File file)
        {
            if (file.size > _maxSize) return false;
            var p = RelPath(file);
            if (_include.Count > 0 && !_include.Any(p.StartsWith)) return false;
            return !_exclude.Any(p.StartsWith);
        }
    }

    private sealed class PkgContext : IDisposable
    {
        private readonly MemoryMappedFile _mmf;
        private readonly MemoryMappedViewAccessor _view;

        public Pkg Pkg { get; }
        public byte[]? Ekpfs { get; }
        public PfsReader Inner { get; }

        private PkgContext(MemoryMappedFile mmf, MemoryMappedViewAccessor view, Pkg pkg, byte[]? ekpfs, PfsReader inner)
        {
            _mmf = mmf;
            _view = view;
            Pkg = pkg;
            Ekpfs = ekpfs;
            Inner = inner;
        }

        public static PkgContext Open(string path)
        {
            Pkg pkg;
            using (var s = File.OpenRead(path))
                pkg = new PkgReader(s).ReadPkg();
            var ekpfs = pkg.GetEkpfs();
            if (ekpfs is null)
                throw new InvalidDataException("GetEkpfs failed: not a fake PKG with a readable image key");

            var mmf = MemoryMappedFile.CreateFromFile(path, FileMode.Open, null, 0, MemoryMappedFileAccess.Read);
            var view = mmf.CreateViewAccessor((long)pkg.Header.pfs_image_offset, (long)pkg.Header.pfs_image_size, MemoryMappedFileAccess.Read);
            var flags = pkg.Header.pfs_flags & ~NewCryptFlag;
            var outer = new PfsReader(view, flags, ekpfs);
            var image = outer.GetFile("pfs_image.dat") ?? throw new InvalidDataException("outer PFS has no pfs_image.dat");
            var inner = new PfsReader(new PFSCReader(image.GetView()));
            return new PkgContext(mmf, view, pkg, ekpfs, inner);
        }

        public void Dispose()
        {
            _view.Dispose();
            _mmf.Dispose();
        }
    }
}
