import com.android.apksig.ApkVerifier;
import com.android.apksig.internal.apk.AndroidBinXmlParser;
import java.io.File;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Run with the Android build-tools apksigner.jar on the class path.
 * Read the installed form of each attribute so a string that looks right
 * in a manifest dump cannot silently replace the required integer flags.
 */
public class VerifyRadioApk {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Pass the path to the signed Radio Deck APK");
        File apk = new File(args[0]);
        ApkVerifier.Result signature = new ApkVerifier.Builder(apk).build().verify();
        if (!signature.isVerified() || !signature.isVerifiedUsingV2Scheme()) {
            throw new IllegalStateException("APK signature check failed: " + signature.getErrors());
        }

        try (ZipFile zip = new ZipFile(apk);
             InputStream manifest = zip.getInputStream(zip.getEntry("AndroidManifest.xml"))) {
            verifyUiText(zip);
            ByteBuffer data = ByteBuffer.wrap(manifest.readAllBytes()).order(ByteOrder.LITTLE_ENDIAN);
            AndroidBinXmlParser parser = new AndroidBinXmlParser(data);
            boolean foundActivity = false;
            boolean foundScanPermission = false;
            boolean foundSdk = false;
            for (int event = parser.next(); event != AndroidBinXmlParser.EVENT_END_DOCUMENT; event = parser.next()) {
                if (event != AndroidBinXmlParser.EVENT_START_ELEMENT) continue;
                if ("uses-sdk".equals(parser.getName())) {
                    requireInteger(parser, 0x01010270, 37, "targetSdkVersion");
                    requireInteger(parser, 0x0101020c, 26, "minSdkVersion");
                    foundSdk = true;
                }
                int name = attribute(parser, 0x01010003); // android.R.attr.name
                if (name < 0) continue;
                String value = parser.getAttributeStringValue(name);
                if ("activity".equals(parser.getName()) &&
                        (".DeckActivity".equals(value) || "uk.g0hvr.radiodeck.DeckActivity".equals(value))) {
                    requireInteger(parser, 0x0101001f, 0x4a0, "configChanges");
                    foundActivity = true;
                }
                if ("uses-permission".equals(parser.getName()) && "android.permission.BLUETOOTH_SCAN".equals(value)) {
                    requireInteger(parser, 0x01010644, 0x10000, "usesPermissionFlags");
                    foundScanPermission = true;
                }
            }
            if (!foundActivity || !foundScanPermission) throw new IllegalStateException("Missing activity or Bluetooth scan permission");
            if (!foundSdk) throw new IllegalStateException("Missing Android SDK declaration");
        }
        System.out.println("Verified APK signature, SDK levels, manifest flags and UTF-8 interface text");
    }

    private static void verifyUiText(ZipFile zip) throws Exception {
        Charset windows = Charset.forName("windows-1252");
        for (ZipEntry entry : Collections.list(zip.entries())) {
            String name = entry.getName();
            if (!name.startsWith("assets/") || !(name.endsWith(".html") || name.endsWith(".css") || name.endsWith(".mjs"))) continue;
            try (InputStream stream = zip.getInputStream(entry)) {
                String text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(stream.readAllBytes())).toString();
                if (text.indexOf('\uFFFD') >= 0) throw new IllegalStateException("Replacement character in " + name);
                for (String glyph : new String[]{"\u2014", "\u00b7", "\u2019", "\u2026"}) {
                    String corrupted = new String(glyph.getBytes(StandardCharsets.UTF_8), windows);
                    if (text.contains(corrupted)) throw new IllegalStateException("Misencoded punctuation in " + name);
                }
            }
        }
    }

    private static int attribute(AndroidBinXmlParser parser, int resourceId) throws Exception {
        for (int index = 0; index < parser.getAttributeCount(); index++) {
            if (parser.getAttributeNameResourceId(index) == resourceId) return index;
        }
        return -1;
    }

    private static void requireInteger(AndroidBinXmlParser parser, int resourceId, int expected, String name) throws Exception {
        int index = attribute(parser, resourceId);
        if (index < 0 || parser.getAttributeValueType(index) != AndroidBinXmlParser.VALUE_TYPE_INT ||
                parser.getAttributeIntValue(index) != expected) {
            throw new IllegalStateException(name + " must be compiled as the integer " + expected);
        }
    }
}
