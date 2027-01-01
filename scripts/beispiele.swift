// Malt erfundene Beispiel-Dokumente als PDF: swift beispiele.swift <Ordner>
import AppKit
let out = CommandLine.arguments[1]
func text(_ s: String, _ r: NSRect, _ size: CGFloat, _ weight: NSFont.Weight = .regular, _ color: NSColor = .black, right: Bool = false) {
    let p = NSMutableParagraphStyle(); p.lineSpacing = 3; if right { p.alignment = .right }
    (s as NSString).draw(in: r, withAttributes: [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color, .paragraphStyle: p])
}
func make(_ file: String, _ firm: String, _ color: NSColor, _ title: String, _ date: String, _ body: String, _ rows: [(String, String)] = [], pages: Int = 1) {
    var box = CGRect(x: 0, y: 0, width: 595, height: 842)
    let ctx = CGContext(URL(fileURLWithPath: "\(out)/\(file).pdf") as CFURL, mediaBox: &box, nil)!
    for page in 1...pages {
        ctx.beginPDFPage(nil)
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        color.setFill(); NSRect(x: 0, y: 790, width: 595, height: 52).fill()
        text(firm, NSRect(x: 50, y: 796, width: 400, height: 32), 20, .bold, .white)
        if page == 1 {
            text("\(firm) · Musterstraße 12 · 12345 Beispielstadt", NSRect(x: 50, y: 725, width: 300, height: 16), 7, .regular, .gray)
            text("Familie Muster\nAm Testweg 3\n54321 Musterdorf", NSRect(x: 50, y: 655, width: 250, height: 64), 11)
            text(date, NSRect(x: 345, y: 640, width: 200, height: 18), 11, .regular, .black, right: true)
            text(title, NSRect(x: 50, y: 585, width: 495, height: 28), 17, .bold)
            text("Guten Tag,\n\n" + body, NSRect(x: 50, y: 400, width: 495, height: 175), 11)
            for (i, row) in rows.enumerated() {
                let y = 370 - CGFloat(i) * 24, last = i == rows.count - 1
                if last { color.withAlphaComponent(0.12).setFill(); NSRect(x: 50, y: y - 4, width: 495, height: 22).fill() }
                text(row.0, NSRect(x: 58, y: y - 2, width: 330, height: 16), 11, last ? .bold : .regular)
                text(row.1, NSRect(x: 390, y: y - 2, width: 147, height: 16), 11, last ? .bold : .regular, .black, right: true)
            }
            text("Mit freundlichen Grüßen\n\(firm)", NSRect(x: 50, y: 130, width: 300, height: 50), 11)
        } else {
            text("\(title) · Anlage \(page - 1)", NSRect(x: 50, y: 730, width: 495, height: 28), 15, .bold)
            text(String(repeating: body + "\n\n", count: 3), NSRect(x: 50, y: 250, width: 495, height: 460), 11)
        }
        text("Seite \(page) von \(pages) · Erfundenes Beispiel", NSRect(x: 50, y: 30, width: 495, height: 14), 8, .regular, .gray)
        ctx.endPDFPage()
    }
    ctx.closePDF()
}
let c = { (h: Int) in NSColor(red: CGFloat(h >> 16) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: 1) }
make("Stromrechnung 2026", "Nordlicht Energie", c(0x1F6F8B), "Jahresrechnung Strom 2026", "04.12.2026", "vielen Dank für Ihr Vertrauen. Hier ist Ihre Abrechnung für den Zeitraum vom 01.12.2025 bis zum 30.11.2026. Ihr Verbrauch lag 6 % unter dem Vorjahr. Den offenen Betrag buchen wir am 18.12.2026 ab.", [("Verbrauch 2.840 kWh", "852,00 €"), ("Grundpreis", "126,00 €"), ("Geleistete Abschläge", "-924,00 €"), ("Offener Betrag", "54,00 €")], pages: 3)
make("Mietvertrag", "Hausverwaltung Birkenhof", c(0x7A4B2A), "Mietvertrag Wohnung 2. OG links", "15.03.2024", "zwischen der Hausverwaltung Birkenhof und Familie Muster wird folgender Mietvertrag über die Wohnung Am Testweg 3 geschlossen. Die Wohnung hat 3 Zimmer, Küche, Bad und 78 m² Wohnfläche.", [("Kaltmiete", "780,00 €"), ("Nebenkosten", "190,00 €"), ("Gesamtmiete", "970,00 €")], pages: 4)
make("Haftpflicht Police", "Sicherfuchs Versicherung", c(0xB5452C), "Ihre Privathaftpflicht", "02.01.2026", "Ihr Versicherungsschutz wurde verlängert. Die Deckungssumme beträgt 50 Millionen Euro. Bitte bewahren Sie diese Police gut auf.", [("Jahresbeitrag", "61,40 €")], pages: 2)
make("Handyrechnung November", "Funkwelle Mobil", c(0x5B3FA0), "Rechnung November 2026", "28.11.2026", "Ihre Mobilfunkrechnung für November. Es sind keine zusätzlichen Kosten angefallen.", [("Tarif Flat M", "14,99 €"), ("Summe", "14,99 €")])
make("Zahnarzt", "Praxis Dr. Beispiel", c(0x2C8C6A), "Rechnung Zahnreinigung", "19.10.2026", "für die professionelle Zahnreinigung am 12.10.2026 erlauben wir uns zu berechnen:", [("Professionelle Zahnreinigung", "95,00 €"), ("Summe", "95,00 €")])
make("Steuerbescheid 2025", "Finanzamt Beispielstadt", c(0x3A4A5E), "Bescheid für 2025 über Einkommensteuer", "21.08.2026", "die Einkommensteuer für 2025 wurde festgesetzt. Es ergibt sich eine Erstattung, die in den nächsten Tagen überwiesen wird.", [("Festgesetzte Steuer", "4.212,00 €"), ("Bereits gezahlt", "4.830,00 €"), ("Erstattung", "618,00 €")], pages: 2)
make("Garantie Waschmaschine", "Elektro Muster", c(0xC27A12), "Kaufbeleg Waschmaschine", "07.05.2026", "vielen Dank für Ihren Einkauf. Dieser Beleg gilt als Nachweis für 24 Monate Gewährleistung.", [("Waschmaschine Blanco 800", "549,00 €"), ("Lieferung", "29,00 €"), ("Summe", "578,00 €")])
make("Gehaltsabrechnung", "Werkstatt Sonnenschein GmbH", c(0x8A6D1D), "Abrechnung November 2026", "30.11.2026", "anbei Ihre Entgeltabrechnung für den Monat November 2026.", [("Bruttogehalt", "3.450,00 €"), ("Abzüge", "-1.198,00 €"), ("Auszahlung", "2.252,00 €")])
make("Kfz Versicherung", "Sicherfuchs Versicherung", c(0xB5452C), "Beitragsrechnung Kfz 2027", "01.12.2026", "der Beitrag für Ihr Fahrzeug wird zum 01.01.2027 fällig. Ihre Schadenfreiheitsklasse ist jetzt SF 12.", [("Haftpflicht", "284,10 €"), ("Teilkasko", "96,30 €"), ("Summe", "380,40 €")])
make("Schulbrief", "Grundschule Am Park", c(0x3E7D32), "Einladung zum Elternabend", "11.11.2026", "wir laden herzlich zum Elternabend am 20.11.2026 um 19 Uhr in die Aula ein. Themen sind der Ausflug im Frühjahr und die neue Schulbücherei.")
make("Wasserrechnung", "Stadtwerke Beispielstadt", c(0x1565C0), "Abrechnung Wasser 2026", "10.12.2026", "Ihr Wasserverbrauch betrug 96 m³. Das Guthaben verrechnen wir mit dem nächsten Abschlag.", [("Trinkwasser", "192,00 €"), ("Abwasser", "230,40 €"), ("Guthaben", "17,60 €")])
make("Arbeitszeugnis", "Werkstatt Sonnenschein GmbH", c(0x8A6D1D), "Zwischenzeugnis", "30.06.2026", "wir bestätigen gern die stets zuverlässige und sehr gute Arbeit in unserem Haus seit dem 01.02.2021.", pages: 2)
