// System-only output for the same vector schematic drawn by the Rust canvas.
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <PDFKit/PDFKit.h>

typedef struct {
    uint32_t op;
    float coordinates[6];
} NodalabSegment;

static NSURL *pdf_file(const char *path) {
    return [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
}

void *nodalab_pdf_open(const char *path, const char *title) {
    @autoreleasepool {
        NSString *name = [NSString stringWithUTF8String:title] ?: @"NODALAB";
        NSDictionary *metadata = @{(__bridge id)kCGPDFContextTitle: name,
                                   (__bridge id)kCGPDFContextCreator: @"NODALAB"};
        return CGPDFContextCreateWithURL((__bridge CFURLRef)pdf_file(path), NULL,
                                        (__bridge CFDictionaryRef)metadata);
    }
}

void nodalab_pdf_page(void *raw, double width, double height, double scale) {
    CGContextRef ctx = raw;
    CGRect box = CGRectMake(0, 0, width, height);
    @autoreleasepool {
        NSData *media = [NSData dataWithBytes:&box length:sizeof(box)];
        NSDictionary *page = @{(__bridge id)kCGPDFContextMediaBox: media};
        CGPDFContextBeginPage(ctx, (__bridge CFDictionaryRef)page);
    }
    CGContextSetGrayFillColor(ctx, 1, 1);
    CGContextFillRect(ctx, box);
    CGContextTranslateCTM(ctx, 0, height);
    CGContextScaleCTM(ctx, scale, -scale);
}
void nodalab_pdf_done_page(void *raw) { CGPDFContextEndPage(raw); }
void nodalab_pdf_close(void *raw) {
    CGPDFContextClose(raw);
    CGContextRelease(raw);
}

void nodalab_pdf_transform(void *raw, int op, float x, float y) {
    CGContextRef ctx = raw;
    switch (op) {
    case 0: CGContextTranslateCTM(ctx, x, y); break;
    case 1: CGContextRotateCTM(ctx, x); break;
    case 2: CGContextScaleCTM(ctx, x, y); break;
    case 3: CGContextSaveGState(ctx); break;
    case 4: CGContextRestoreGState(ctx); break;
    }
}

void nodalab_pdf_path(void *raw, const NodalabSegment *segments, size_t count,
                      float gray, float alpha, float width, int mode,
                      int cap, int join, const float *dashes, size_t dash_count,
                      size_t dash_offset) {
    CGContextRef ctx = raw;
    CGContextBeginPath(ctx);
    for (size_t i = 0; i < count; ++i) {
        const NodalabSegment *s = segments + i;
        const float *c = s->coordinates;
        switch (s->op) {
        case 0: CGContextMoveToPoint(ctx, c[0], c[1]); break;
        case 1: CGContextAddLineToPoint(ctx, c[0], c[1]); break;
        case 2: CGContextAddQuadCurveToPoint(ctx, c[0], c[1], c[2], c[3]); break;
        case 3: CGContextAddCurveToPoint(ctx, c[0], c[1], c[2], c[3], c[4], c[5]); break;
        case 4: CGContextClosePath(ctx); break;
        }
    }
    if (mode < 2) {
        CGContextSetGrayFillColor(ctx, gray, alpha);
        CGContextDrawPath(ctx, mode == 0 ? kCGPathFill : kCGPathEOFill);
        return;
    }
    CGContextSetGrayStrokeColor(ctx, gray, alpha);
    CGContextSetLineWidth(ctx, width);
    CGContextSetLineCap(ctx, cap);
    CGContextSetLineJoin(ctx, join);
    CGFloat lengths[32];
    size_t n = MIN(dash_count, 32);
    CGFloat phase = 0;
    for (size_t i = 0; i < n; ++i) {
        lengths[i] = dashes[i];
        if (i < dash_offset) phase += lengths[i];
    }
    CGContextSetLineDash(ctx, phase, n ? lengths : NULL, n);
    CGContextStrokePath(ctx);
}

void nodalab_pdf_text(void *raw, const unsigned char *bytes, size_t length,
                      float x, float y, float size, float gray, float alpha,
                      int horizontal, int vertical, int mono, int bold) {
    @autoreleasepool {
        CGContextRef ctx = raw;
        NSString *source = [[NSString alloc] initWithBytes:bytes length:length
                                                  encoding:NSUTF8StringEncoding];
        if (!source.length || !isfinite(size) || size <= 0) return;
        NSFont *font = mono ? [NSFont monospacedSystemFontOfSize:size
                                                      weight:bold ? NSFontWeightBold : NSFontWeightRegular]
                            : [NSFont systemFontOfSize:size
                                               weight:bold ? NSFontWeightBold : NSFontWeightRegular];
        CGColorRef ink = CGColorCreateGenericGray(gray, alpha);
        NSDictionary *attributes = @{(__bridge id)kCTFontAttributeName: font,
                                     (__bridge id)kCTForegroundColorAttributeName: (__bridge id)ink};
        NSArray<NSString *> *lines = [source componentsSeparatedByCharactersInSet:
                                       [NSCharacterSet newlineCharacterSet]];
        CGContextSetTextMatrix(ctx, CGAffineTransformMakeScale(1, -1));
        for (NSUInteger i = 0; i < lines.count; ++i) {
            NSAttributedString *styled = [[NSAttributedString alloc] initWithString:lines[i]
                                                                        attributes:attributes];
            CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)styled);
            CGFloat asc, desc, leading;
            CGFloat width = CTLineGetTypographicBounds(line, &asc, &desc, &leading);
            CGFloat left = x - (horizontal == 1 ? width/2 : horizontal == 2 ? width : 0);
            CGFloat height = (asc + desc + leading) * lines.count;
            CGFloat top = y - (vertical == 1 ? height/2 : vertical == 2 ? height : 0);
            CGContextSetTextPosition(ctx, left, top + asc + i * (asc + desc + leading));
            CTLineDraw(line, ctx);
            CFRelease(line);
        }
        CGColorRelease(ink);
    }
}

void nodalab_pdf_image(void *raw, const unsigned char *rgba, uint32_t width, uint32_t height,
                       float x, float y, float w, float h) {
    if (width == 0 || height == 0 || w <= 0 || h <= 0) return;
    CGContextRef ctx = raw;
    size_t row = (size_t)width * 4;
    // Copy into stable CoreGraphics-owned storage, since it may defer writing
    // image data until the page or document is finished.
    CFDataRef pixels = CFDataCreate(kCFAllocatorDefault, rgba, row * height);
    if (!pixels) return;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(pixels);
    CFRelease(pixels);
    if (!provider) return;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGImageRef image = CGImageCreate(width, height, 8, 32, row, rgb,
                                     kCGImageAlphaLast | kCGBitmapByteOrderDefault,
                                     provider, NULL, true, kCGRenderingIntentDefault);
    CGColorSpaceRelease(rgb);
    CGDataProviderRelease(provider);
    if (image) {
        CGContextSaveGState(ctx);
        CGContextTranslateCTM(ctx, x, y + h);
        CGContextScaleCTM(ctx, 1, -1);
        CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), image);
        CGContextRestoreGState(ctx);
        CGImageRelease(image);
    }
}

int nodalab_pdf_print(const char *path, const char *title) {
    @autoreleasepool {
        PDFDocument *document = [[PDFDocument alloc] initWithURL:pdf_file(path)];
        if (!NSThread.isMainThread || document.pageCount == 0) return 0;
        NSPrintInfo *info = [NSPrintInfo.sharedPrintInfo copy];
        NSRect box = [[document pageAtIndex:0] boundsForBox:kPDFDisplayBoxMediaBox];
        info.paperSize = NSMakeSize(MIN(box.size.width, box.size.height),
                                    MAX(box.size.width, box.size.height));
        info.orientation = box.size.width > box.size.height ?
            NSPaperOrientationLandscape : NSPaperOrientationPortrait;
        info.leftMargin = info.rightMargin = info.bottomMargin = info.topMargin = 0;
        info.scalingFactor = 1;
        info.horizontallyCentered = info.verticallyCentered = YES;
        info.dictionary[NSPrintAllPages] = @YES;
        info.dictionary[NSPrintFirstPage] = @1;
        info.dictionary[NSPrintLastPage] = @(document.pageCount);
        NSPrintOperation *job = [document printOperationForPrintInfo:info
                                                       scalingMode:kPDFPrintPageScaleDownToFit
                                                        autoRotate:NO];
        if (!job) return 0;
        job.jobTitle = [NSString stringWithUTF8String:title] ?: @"NODALAB";
        job.showsPrintPanel = YES;
        job.printPanel.options = NSPrintPanelShowsCopies | NSPrintPanelShowsPaperSize |
            NSPrintPanelShowsOrientation | NSPrintPanelShowsScaling | NSPrintPanelShowsPreview |
            (document.pageCount > 1 ? NSPrintPanelShowsPageRange : 0);
        return [job runOperation] ? 1 : 2;  // Closing/canceling the panel is not a print.
    }
}

int nodalab_pdf_probe(const char *path, size_t index, const char *text, double *width, double *height) {
    @autoreleasepool {
        PDFDocument *document = [[PDFDocument alloc] initWithURL:pdf_file(path)];
        if (index >= document.pageCount) return 0;
        PDFPage *page = [document pageAtIndex:index];
        NSRect box = [page boundsForBox:kPDFDisplayBoxMediaBox];
        *width = box.size.width;
        *height = box.size.height;
        NSString *query = [NSString stringWithUTF8String:text];
        return (query.length == 0 || [page.string containsString:query]) ? 1 : 0;
    }
}
