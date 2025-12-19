use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use indicatif::{MultiProgress, ProgressBar};
use rayon::prelude::*;
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Parser)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// ORC файлы для обработки
    files: Vec<PathBuf>,

    /// Режим вывода
    #[arg(short, long, value_enum, default_value = "summary")]
    output: OutputMode,

    /// Максимальное количество строк для вывода
    #[arg(short, long, default_value = "10")]
    limit: Option<usize>,

    /// Показать схему данных
    #[arg(long)]
    schema: bool,

    /// Использовать меньше ядер чем доступно
    #[arg(long)]
    threads: Option<usize>,

    /// Режим отладки
    #[arg(short, long)]
    verbose: bool,

    /// Показать статистику по страйпам
    #[arg(long)]
    stripe_stats: bool,
}

#[derive(Clone, ValueEnum, PartialEq)]
enum OutputMode {
    Summary,
    Json,
    Csv,
    Debug,
    Statistics,
}

#[derive(Debug, Serialize, Clone)]
struct FileStats {
    filename: String,
    size_bytes: u64,
    processing_time_ms: u64,
    is_valid: bool,
    magic_number: String,
    error_message: Option<String>,
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn analyze_orc_file(
    path: &Path,
    mode: &OutputMode,
    _show_schema: bool,
    _stripe_stats: bool,
    verbose: bool,
    pb: Option<ProgressBar>,
) -> Result<FileStats> {
    let start_time = Instant::now();

    if verbose {
        println!("Начинаем обработку файла: {}", path.display());
    }

    // Получаем размер файла
    let file_size = std::fs::metadata(path)?.len();

    // Открываем файл и проверяем магическое число
    let mut file = File::open(path).context("Не удалось открыть файл")?;
    
    // Проверяем магическое число ORC
    let mut magic = [0u8; 3];
    file.read_exact(&mut magic).context("Не удалось прочитать магическое число")?;
    
    let magic_str = String::from_utf8_lossy(&magic).to_string();
    let is_valid = &magic == b"ORC";

    // Пытаемся использовать orc-rust для получения дополнительной информации
    let mut error_message = None;
    
    if is_valid {
        // Сбрасываем позицию файла
        file.seek(SeekFrom::Start(0))?;
        
        match orc_rust::ArrowReaderBuilder::try_new(file) {
            Ok(builder) => {
                let _reader = builder.build();
                if verbose {
                    println!("✓ Успешно создан ORC ридер для {}", path.display());
                    println!("  Файл имеет корректную структуру ORC");
                }
                
                // Здесь можно добавить дополнительную логику для извлечения метаданных
                // когда API станет более стабильным
            }
            Err(e) => {
                let error_str = format!("{}", e);
                if error_str.contains("Failed to decode proto") || error_str.contains("invalid wire type") {
                    error_message = Some(format!("Файл имеет магическое число ORC, но структура повреждена или неполная"));
                } else {
                    error_message = Some(format!("Ошибка парсинга: {}", e));
                }
            }
        }
    } else {
        error_message = Some(format!("Неверное магическое число: {}, ожидается 'ORC'", magic_str));
    }

    // Создаем результат перед выводом
    let result = FileStats {
        filename: path.display().to_string(),
        size_bytes: file_size,
        processing_time_ms: start_time.elapsed().as_millis() as u64,
        is_valid,
        magic_number: magic_str.clone(),
        error_message: error_message.clone(),
    };

    // Обрабатываем вывод в зависимости от режима
    match mode {
        OutputMode::Json => {
            let output = serde_json::json!({
                "file": path.display().to_string(),
                "size_bytes": file_size,
                "magic_number": magic_str,
                "is_valid": is_valid,
                "error_message": error_message,
            });
            println!("{}", serde_json::to_string_pretty(&output)?);
        }
        OutputMode::Debug => {
            println!("\n=== ДЕБАГ ИНФОРМАЦИЯ ДЛЯ {} ===", path.display());
            println!("Путь: {}", path.display());
            println!("Размер файла: {} ({})", format_size(file_size), file_size);
            println!("Магическое число: {} ({})", magic_str, if is_valid { "✅ VALID" } else { "❌ INVALID" });
            
            if let Some(error) = &error_message {
                println!("⚠️  Статус: {}", error);
                
                if error.contains("структура повреждена") {
                    println!("💡 Совет: Файл имеет правильное магическое число ORC, но не содержит");
                    println!("   корректную структуру protobuf. Возможно, это тестовый файл или");
                    println!("   файл поврежден. Для создания настоящих ORC файлов используйте");
                    println!("   Apache Spark, Hive или pyarrow.");
                }
            } else if is_valid {
                println!("✅ Статус: Файл успешно распознан как корректный ORC");
            }
            
            // Показываем первые 32 байта файла
            let mut file = File::open(path)?;
            let header_size = std::cmp::min(32, file_size as usize);
            let mut header = vec![0u8; header_size];
            file.read_exact(&mut header)?;
            
            println!("\nПервые {} байт файла:", header.len());
            print!("  Hex: ");
            for (i, byte) in header.iter().enumerate() {
                if i > 0 && i % 8 == 0 { print!("  "); }
                print!("{:02X} ", byte);
            }
            println!("\n  ASCII: {:?}", String::from_utf8_lossy(&header)
                .chars()
                .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '.' })
                .collect::<String>());
        }
        OutputMode::Statistics => {
            println!("\n=== СТАТИСТИКА ДЛЯ {} ===", path.display());
            println!("Файл: {}", path.display());
            println!("Размер: {}", format_size(file_size));
            println!("Магическое число: {}", magic_str);
            println!("Валидный ORC: {}", if is_valid { "Да" } else { "Нет" });
            
            if let Some(error) = &error_message {
                println!("Ошибка: {}", error);
            }
        }
        OutputMode::Summary => {
            // В режиме summary минимальный вывод
            if verbose {
                println!("Обработан: {} - {} ({})", 
                    path.display(), 
                    if is_valid { "VALID" } else { "INVALID" },
                    format_size(file_size)
                );
            }
        }
        OutputMode::Csv => {
            // CSV вывод базовой информации
            println!("filename,size_bytes,magic_number,is_valid,error_message");
            println!("{},{},{},{},\"{}\"",
                path.display(),
                file_size,
                magic_str,
                is_valid,
                error_message.unwrap_or_default()
            );
        }
    }

    // Обновляем прогресс-бар
    if let Some(pb) = pb {
        pb.inc(1);
    }

    Ok(result)
}

fn main() -> Result<()> {
    let args = Args::parse();

    if args.files.is_empty() {
        eprintln!("Ошибка: Необходимо указать хотя бы один ORC файл");
        eprintln!("Использование: orc-reader <файлы...>");
        eprintln!("Пример: orc-reader data/*.orc");
        std::process::exit(1);
    }

    // Настраиваем пул потоков
    let num_threads = args.threads.unwrap_or_else(num_cpus::get);

    println!("ORC Reader v{}", env!("CARGO_PKG_VERSION"));
    println!("Используем {} потоков для обработки", num_threads);

    rayon::ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build_global()
        .context("Не удалось создать пул потоков")?;

    let multi_progress = MultiProgress::new();
    let mode = args.output;
    let show_schema = args.schema;
    let stripe_stats = args.stripe_stats;
    let verbose = args.verbose;

    let stats = Arc::new(Mutex::new(Vec::new()));
    let file_errors = Arc::new(Mutex::new(Vec::new()));

    // Обрабатываем файлы параллельно
    args.files.par_iter().for_each(|file_path| {
        let mode = mode.clone();
        let stats = Arc::clone(&stats);
        let file_errors = Arc::clone(&file_errors);

        let pb = multi_progress.add(ProgressBar::new_spinner());
        pb.set_message(format!("Анализ {}", file_path.display()));

        match analyze_orc_file(
            file_path,
            &mode,
            show_schema,
            stripe_stats,
            verbose,
            Some(pb.clone()),
        ) {
            Ok(file_stats) => {
                stats.lock().unwrap().push(file_stats);
                pb.finish_with_message(format!("✓ {}", file_path.display()));
            }
            Err(e) => {
                let error_msg = format!("Ошибка обработки {}: {}", file_path.display(), e);
                file_errors.lock().unwrap().push(error_msg.clone());
                pb.finish_with_message(format!("✗ {}", error_msg));
            }
        }
    });

    // Выводим итоговую статистику
    let final_stats = stats.lock().unwrap();
    let errors = file_errors.lock().unwrap();

    if !errors.is_empty() {
        println!("\n=== ОШИБКИ ===");
        for error in errors.iter() {
            println!("{}", error);
        }
    }

    if !final_stats.is_empty() && (mode == OutputMode::Summary || mode == OutputMode::Statistics) {
        println!("\n=== ИТОГОВАЯ СТАТИСТИКА ===");
        println!("{:<40} {:>15} {:>10} {:>12} {:>10}",
            "Файл", "Размер", "Валидный", "Время(мс)", "Магическое число");
        println!("{}", "-".repeat(100));

        let mut total_size = 0;
        let mut total_time = 0;
        let mut valid_files = 0;

        for stat in final_stats.iter() {
            let filename = Path::new(&stat.filename)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();

            println!("{:<40} {:>15} {:>10} {:>12} {:>10}",
                filename,
                format_size(stat.size_bytes),
                if stat.is_valid { "Да" } else { "Нет" },
                stat.processing_time_ms,
                stat.magic_number
            );

            total_size += stat.size_bytes;
            total_time += stat.processing_time_ms;
            if stat.is_valid {
                valid_files += 1;
            }
        }

        println!("{}", "-".repeat(100));
        println!("{:<40} {:>15} {:>10} {:>12}",
            "ВСЕГО:",
            format_size(total_size),
            format!("{}/{}", valid_files, final_stats.len()),
            total_time
        );

        if final_stats.len() > 1 {
            let avg_time = total_time / final_stats.len() as u64;
            let avg_size = total_size / final_stats.len() as u64;

            println!("{:<40} {:>15} {:>10} {:>12}",
                "СРЕДНЕЕ:",
                format_size(avg_size),
                format!("{:.1}%", (valid_files as f64 / final_stats.len() as f64) * 100.0),
                avg_time
            );
        }
    }

    Ok(())
}