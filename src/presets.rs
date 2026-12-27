use crate::model::{ExtensionConfig, LanguagePreset, RegistryScope, TemplateMode};

/// Starter packs for effortless one-click batch setup.
#[derive(Debug, Clone)]
pub struct PresetPack {
    pub name: &'static str,
    pub description: &'static str,
    pub extensions: &'static [&'static str],
}

pub fn preset_packs() -> &'static [PresetPack] {
    &[
        PresetPack {
            name: "Web Essentials",
            description: "HTML, CSS, JavaScript, TypeScript, JSX, TSX, SVG",
            extensions: &[".html", ".css", ".js", ".ts", ".jsx", ".tsx", ".svg"],
        },
        PresetPack {
            name: "Systems & Native",
            description: "Rust, C, C++, C Header, Go, Zig",
            extensions: &[".rs", ".c", ".cpp", ".h", ".go", ".zig"],
        },
        PresetPack {
            name: "Backend & App",
            description: "Python, Java, Kotlin, C#, Ruby, PHP, Lua, Swift",
            extensions: &[".py", ".java", ".kt", ".cs", ".rb", ".php", ".lua", ".swift"],
        },
        PresetPack {
            name: "Data & Config",
            description: "JSON, YAML, TOML, XML, INI, ENV, CSV, SQL, GraphQL",
            extensions: &[
                ".json", ".yaml", ".toml", ".xml", ".ini", ".env", ".csv", ".sql", ".graphql",
            ],
        },
        PresetPack {
            name: "Scripts & DevOps",
            description: "Shell, Batch, PowerShell, Makefile, Dockerfile, Gitignore",
            extensions: &[".sh", ".bat", ".ps1", ".cmd", ".dockerfile", ".makefile", ".tf"],
        },
        PresetPack {
            name: "Docs & Notes",
            description: "Markdown, MDX, Plain Text, Log, AsciiDoc, LaTeX, Diagram",
            extensions: &[".md", ".mdx", ".rst", ".adoc", ".tex", ".mmd", ".log"],
        },
    ]
}

/// 48 curated programming, web, data, config, database, DevOps, scripting & documentation presets.
pub fn builtin_presets() -> &'static [LanguagePreset] {
    &[
        // --- Languages ---
        LanguagePreset {
            extension: ".py",
            display_name: "Python File",
            category: "Languages",
            default_template_filename: "template.py",
            starter_content: "#!/usr/bin/env python3\n\n\ndef main() -> None:\n    pass\n\n\nif __name__ == \"__main__\":\n    main()\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".go",
            display_name: "Go Source File",
            category: "Languages",
            default_template_filename: "template.go",
            starter_content: "package main\n\nfunc main() {\n\t\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".rs",
            display_name: "Rust Source File",
            category: "Languages",
            default_template_filename: "template.rs",
            starter_content: "fn main() {\n    \n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".cpp",
            display_name: "C++ Source File",
            category: "Languages",
            default_template_filename: "template.cpp",
            starter_content: "#include <iostream>\n\nint main() {\n    return 0;\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".c",
            display_name: "C Source File",
            category: "Languages",
            default_template_filename: "template.c",
            starter_content: "#include <stdio.h>\n\nint main(void) {\n    return 0;\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".h",
            display_name: "C/C++ Header File",
            category: "Languages",
            default_template_filename: "template.h",
            starter_content: "#pragma once\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".hpp",
            display_name: "C++ Header File",
            category: "Languages",
            default_template_filename: "template.hpp",
            starter_content: "#pragma once\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".java",
            display_name: "Java Source File",
            category: "Languages",
            default_template_filename: "template.java",
            starter_content: "public class Main {\n    public static void main(String[] args) {\n        \n    }\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".cs",
            display_name: "C# Source File",
            category: "Languages",
            default_template_filename: "template.cs",
            starter_content: "namespace App;\n\npublic class Program\n{\n    public static void Main(string[] args)\n    {\n        \n    }\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".kt",
            display_name: "Kotlin Source File",
            category: "Languages",
            default_template_filename: "template.kt",
            starter_content: "fun main() {\n    \n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".swift",
            display_name: "Swift Source File",
            category: "Languages",
            default_template_filename: "template.swift",
            starter_content: "import Foundation\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".zig",
            display_name: "Zig Source File",
            category: "Languages",
            default_template_filename: "template.zig",
            starter_content: "const std = @import(\"std\");\n\npub fn main() !void {\n    \n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".rb",
            display_name: "Ruby Script",
            category: "Languages",
            default_template_filename: "template.rb",
            starter_content: "# frozen_string_literal: true\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".php",
            display_name: "PHP Script",
            category: "Languages",
            default_template_filename: "template.php",
            starter_content: "<?php\n\ndeclare(strict_types=1);\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".lua",
            display_name: "Lua Script",
            category: "Languages",
            default_template_filename: "template.lua",
            starter_content: "-- Lua script\n\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".dart",
            display_name: "Dart Source File",
            category: "Languages",
            default_template_filename: "template.dart",
            starter_content: "void main() {\n  \n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".r",
            display_name: "R Script",
            category: "Languages",
            default_template_filename: "template.r",
            starter_content: "# R script\n\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".scala",
            display_name: "Scala Source File",
            category: "Languages",
            default_template_filename: "template.scala",
            starter_content: "@main def main(): Unit =\n  println(\"Hello\")\n",
            recommended_mode: TemplateMode::FileName,
        },

        // --- Web ---
        LanguagePreset {
            extension: ".js",
            display_name: "JavaScript File",
            category: "Web",
            default_template_filename: "template.js",
            starter_content: "\"use strict\";\n\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".ts",
            display_name: "TypeScript File",
            category: "Web",
            default_template_filename: "template.ts",
            starter_content: "export {};\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".jsx",
            display_name: "React JSX Component",
            category: "Web",
            default_template_filename: "template.jsx",
            starter_content: "export default function Component() {\n  return (\n    <div>\n      \n    </div>\n  );\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".tsx",
            display_name: "React TSX Component",
            category: "Web",
            default_template_filename: "template.tsx",
            starter_content: "export default function Component() {\n  return (\n    <div>\n      \n    </div>\n  );\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".html",
            display_name: "HTML Document",
            category: "Web",
            default_template_filename: "template.html",
            starter_content: "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"UTF-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n  <title>Document</title>\n</head>\n<body>\n  \n</body>\n</html>\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".css",
            display_name: "CSS Stylesheet",
            category: "Web",
            default_template_filename: "template.css",
            starter_content: "/* Stylesheet */\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".scss",
            display_name: "SCSS Stylesheet",
            category: "Web",
            default_template_filename: "template.scss",
            starter_content: "// SCSS Stylesheet\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".vue",
            display_name: "Vue Component",
            category: "Web",
            default_template_filename: "template.vue",
            starter_content: "<script setup lang=\"ts\">\n</script>\n\n<template>\n  <div></div>\n</template>\n\n<style scoped>\n</style>\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".svelte",
            display_name: "Svelte Component",
            category: "Web",
            default_template_filename: "template.svelte",
            starter_content: "<script lang=\"ts\">\n</script>\n\n<main>\n</main>\n\n<style>\n</style>\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".svg",
            display_name: "SVG Vector Image",
            category: "Web",
            default_template_filename: "template.svg",
            starter_content: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\n  \n</svg>\n",
            recommended_mode: TemplateMode::FileName,
        },

        // --- Data & Config ---
        LanguagePreset {
            extension: ".json",
            display_name: "JSON File",
            category: "Data & Config",
            default_template_filename: "template.json",
            starter_content: "{\n  \n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".xml",
            display_name: "XML Document",
            category: "Data & Config",
            default_template_filename: "template.xml",
            starter_content: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n  \n</root>\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".yaml",
            display_name: "YAML File",
            category: "Data & Config",
            default_template_filename: "template.yaml",
            starter_content: "---\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".yml",
            display_name: "YAML File (.yml)",
            category: "Data & Config",
            default_template_filename: "template.yml",
            starter_content: "---\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".toml",
            display_name: "TOML Configuration",
            category: "Data & Config",
            default_template_filename: "template.toml",
            starter_content: "",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".ini",
            display_name: "INI Configuration",
            category: "Data & Config",
            default_template_filename: "template.ini",
            starter_content: "[section]\nkey=value\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".env",
            display_name: "Environment Variables File",
            category: "Data & Config",
            default_template_filename: "template.env",
            starter_content: "# Environment variables\n",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".csv",
            display_name: "CSV Spreadsheet Data",
            category: "Data & Config",
            default_template_filename: "template.csv",
            starter_content: "",
            recommended_mode: TemplateMode::NullFile,
        },
        LanguagePreset {
            extension: ".sql",
            display_name: "SQL Query Script",
            category: "Data & Config",
            default_template_filename: "template.sql",
            starter_content: "-- SQL query\nSELECT 1;\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".graphql",
            display_name: "GraphQL Schema / Query",
            category: "Data & Config",
            default_template_filename: "template.graphql",
            starter_content: "type Query {\n  hello: String\n}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".proto",
            display_name: "Protocol Buffers File",
            category: "Data & Config",
            default_template_filename: "template.proto",
            starter_content: "syntax = \"proto3\";\n\npackage app;\n",
            recommended_mode: TemplateMode::FileName,
        },

        // --- Scripts & DevOps ---
        LanguagePreset {
            extension: ".sh",
            display_name: "Shell Script",
            category: "Scripts & DevOps",
            default_template_filename: "template.sh",
            starter_content: "#!/usr/bin/env bash\nset -euo pipefail\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".bat",
            display_name: "Windows Batch Script",
            category: "Scripts & DevOps",
            default_template_filename: "template.bat",
            starter_content: "@echo off\r\nsetlocal\r\n\r\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".cmd",
            display_name: "Windows Command Script",
            category: "Scripts & DevOps",
            default_template_filename: "template.cmd",
            starter_content: "@echo off\r\nsetlocal\r\n\r\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".ps1",
            display_name: "PowerShell Script",
            category: "Scripts & DevOps",
            default_template_filename: "template.ps1",
            starter_content: "Set-StrictMode -Version Latest\r\n$ErrorActionPreference = 'Stop'\r\n\r\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".dockerfile",
            display_name: "Dockerfile",
            category: "Scripts & DevOps",
            default_template_filename: "template.dockerfile",
            starter_content: "FROM alpine:latest\nWORKDIR /app\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".makefile",
            display_name: "Makefile",
            category: "Scripts & DevOps",
            default_template_filename: "template.makefile",
            starter_content: ".PHONY: all\n\nall:\n\t@echo \"Hello\"\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".tf",
            display_name: "Terraform Configuration",
            category: "Scripts & DevOps",
            default_template_filename: "template.tf",
            starter_content: "terraform {\n  required_version = \">= 1.6\"\n}\n",
            recommended_mode: TemplateMode::FileName,
        },

        // --- Docs & Notes ---
        LanguagePreset {
            extension: ".md",
            display_name: "Markdown Document",
            category: "Docs & Notes",
            default_template_filename: "template.md",
            starter_content: "# Title\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".mdx",
            display_name: "MDX Document",
            category: "Docs & Notes",
            default_template_filename: "template.mdx",
            starter_content: "# Title\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".rst",
            display_name: "reStructuredText Document",
            category: "Docs & Notes",
            default_template_filename: "template.rst",
            starter_content: "Title\n=====\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".adoc",
            display_name: "AsciiDoc Document",
            category: "Docs & Notes",
            default_template_filename: "template.adoc",
            starter_content: "= Title\n\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".tex",
            display_name: "LaTeX Document",
            category: "Docs & Notes",
            default_template_filename: "template.tex",
            starter_content: "\\documentclass{article}\n\\begin{document}\n\n\\end{document}\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".mmd",
            display_name: "Mermaid Diagram",
            category: "Docs & Notes",
            default_template_filename: "template.mmd",
            starter_content: "flowchart TD\n    A[Start] --> B[End]\n",
            recommended_mode: TemplateMode::FileName,
        },
        LanguagePreset {
            extension: ".log",
            display_name: "Log File",
            category: "Docs & Notes",
            default_template_filename: "template.log",
            starter_content: "",
            recommended_mode: TemplateMode::NullFile,
        },
    ]
}

pub fn preset_to_config(preset: &LanguagePreset, scope: RegistryScope) -> ExtensionConfig {
    let use_file = preset.recommended_mode == TemplateMode::FileName;
    ExtensionConfig {
        extension: preset.extension.to_string(),
        display_name: preset.display_name.to_string(),
        scope,
        template_mode: preset.recommended_mode,
        template_content: if use_file {
            Some(preset.starter_content.to_string())
        } else {
            None
        },
        custom_template_source: None,
        template_filename: Some(preset.default_template_filename.to_string()),
        create_prog_id_if_missing: true,
        custom_prog_id: None,
        item_name: None,
        allow_overwrite: false,
    }
}

pub fn find_preset(ext: &str) -> Option<&'static LanguagePreset> {
    let lower = ext.trim().to_lowercase();
    let normalized = if lower.starts_with('.') {
        lower
    } else {
        format!(".{lower}")
    };
    builtin_presets()
        .iter()
        .find(|p| p.extension.eq_ignore_ascii_case(&normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_all_18_required_extensions() {
        let required = [
            ".py", ".go", ".rs", ".js", ".ts", ".cpp", ".c", ".java", ".json", ".html", ".css",
            ".xml", ".yaml", ".toml", ".md", ".sh", ".bat", ".ps1",
        ];
        for ext in required {
            assert!(
                find_preset(ext).is_some(),
                "Missing required preset for {ext}"
            );
        }
        assert!(builtin_presets().len() >= 50);
    }

    #[test]
    fn all_pack_extensions_exist_in_presets() {
        for pack in preset_packs() {
            for ext in pack.extensions {
                assert!(
                    find_preset(ext).is_some(),
                    "Pack '{}' references missing preset '{ext}'",
                    pack.name
                );
            }
        }
    }

    #[test]
    fn no_duplicate_presets() {
        let mut seen = std::collections::HashSet::new();
        for p in builtin_presets() {
            assert!(
                seen.insert(p.extension.to_lowercase()),
                "Duplicate preset: {}",
                p.extension
            );
        }
    }
}
