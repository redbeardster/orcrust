use anyhow::Result;
use std::fs::File;
use std::io::Write;

fn main() -> Result<()> {
    println!("🔧 Создание тестового файла для демонстрации ORC Reader...");
    println!();

    // Создаем несколько тестовых файлов для демонстрации различных сценариев

    // 1. Файл с правильным магическим числом ORC (но неполной структурой)
    create_orc_like_file()?;
    
    // 2. Файл с неправильным магическим числом
    create_invalid_file()?;
    
    // 3. Обычный текстовый файл
    create_text_file()?;

    println!("✅ Созданы тестовые файлы:");
    println!("   • test_dummy.orc     - файл с магическим числом ORC (неполная структура)");
    println!("   • test_invalid.orc   - файл с неправильным магическим числом");
    println!("   • test_text.txt      - обычный текстовый файл");
    println!();
    println!("🧪 Примеры использования:");
    println!("   cargo run --bin orc-reader -- test_dummy.orc --output debug");
    println!("   cargo run --bin orc-reader -- test_*.* --verbose");
    println!("   cargo run --bin orc-reader -- test_dummy.orc --output json");
    println!();
    println!("⚠️  Примечание: test_dummy.orc содержит только магическое число ORC");
    println!("   и не является полноценным ORC файлом. Для создания настоящих ORC");
    println!("   файлов используйте Apache Spark, Hive, pyarrow или другие инструменты.");

    Ok(())
}

fn create_orc_like_file() -> Result<()> {
    // Магическое число ORC: "ORC"
    let magic = b"ORC";

    // Создаем заголовок файла
    let mut data = Vec::new();
    data.extend_from_slice(magic);

    // Добавляем версию (0.12)
    data.push(0);
    data.push(12);

    // Добавляем немного тестовых данных (имитируем содержимое)
    for i in 0..50 {
        data.extend_from_slice(&format!("Test row {}\n", i).as_bytes());
    }

    // Сохраняем в файл
    let mut file = File::create("test_dummy.orc")?;
    file.write_all(&data)?;

    Ok(())
}

fn create_invalid_file() -> Result<()> {
    // Неправильное магическое число
    let magic = b"XYZ";

    let mut data = Vec::new();
    data.extend_from_slice(magic);
    data.extend_from_slice(b"This is not a real ORC file");

    let mut file = File::create("test_invalid.orc")?;
    file.write_all(&data)?;

    Ok(())
}

fn create_text_file() -> Result<()> {
    let content = "This is a plain text file, not an ORC file.\nIt should be detected as invalid.\n";
    
    let mut file = File::create("test_text.txt")?;
    file.write_all(content.as_bytes())?;

    Ok(())
}
