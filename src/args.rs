use std::path::PathBuf;
use mvutils::utils::TetrahedronOp;
use crate::compiler::VERSION;

#[derive(Debug, Copy, Clone)]
pub enum WarningType {
    Off,
    Warn,
    Error
}

#[derive(Debug, Clone)]
pub struct VkslCompilerWarningOptions {

}

impl VkslCompilerWarningOptions {
    pub fn all_err() -> Self {
        VkslCompilerWarningOptions {}
    }

    pub fn all() -> Self {
        VkslCompilerWarningOptions {}
    }

    pub fn default() -> Self {
        VkslCompilerWarningOptions {}
    }

    pub fn none() -> Self {
        VkslCompilerWarningOptions {}
    }

    pub fn set(&mut self, warning: &str, value: WarningType) -> Result<(), String> {
        match warning {
            "all" => {
                match value {
                    WarningType::Off => *self = Self::none(),
                    WarningType::Warn => *self = Self::all(),
                    WarningType::Error => *self = Self::all_err(),
                }
            }
            _ => return Err(format!("Unknown warning: {}", warning))
        }
        Ok(())
    }

    pub fn set_error(&mut self) {
        // any warnings on WARN get turned to ERROR
    }
}

#[derive(Debug, Clone)]
pub struct VkslCompilerOptimizationOptions {
    // O1

    // O2

    // O3

    // Oe
    pub force_cost_eval: bool,
}

#[allow(non_snake_case)]
impl VkslCompilerOptimizationOptions {
    pub fn O0() -> Self {
        VkslCompilerOptimizationOptions {
            force_cost_eval: false,
        }
    }

    pub fn O1() -> Self {
        VkslCompilerOptimizationOptions {
            force_cost_eval: false,
        }
    }

    pub fn O2() -> Self {
        VkslCompilerOptimizationOptions {
            force_cost_eval: false,
        }
    }

    pub fn O3() -> Self {
        VkslCompilerOptimizationOptions {
            force_cost_eval: false,
        }
    }

    pub fn Oe() -> Self {
        VkslCompilerOptimizationOptions {
            force_cost_eval: true,
        }
    }

    pub fn set(&mut self, option: &str, value: bool) -> Result<(), String> {
        match option {
            "force-const-eval" => self.force_cost_eval = value,
            _ => return Err(format!("Unknown optimization: {}", option))
        }
        Ok(())
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub enum FeatureState {
    #[default]
    Default,
    Enable,
    Disable
}

impl FeatureState {
    pub fn set(&mut self, value: bool) {
        *self = if value { FeatureState::Enable } else { FeatureState::Disable };
    }
    
    pub fn try_set(&mut self, value: bool) -> Result<(), String> {
        match self {
            FeatureState::Default => {
                self.set(value);
                Ok(())
            },
            FeatureState::Enable => {
                if !value {
                    Err("attempted to disable a feature that has previously been explicitly enabled".to_string())
                } else { Ok(()) }
            }
            FeatureState::Disable => {
                if !value {
                    Err("attempted to enable a feature that has previously been explicitly disabled".to_string())
                } else { Ok(()) }
            }
        }
    }
    
    pub fn state(&self, default: bool) -> bool {
        match self {
            FeatureState::Default => default,
            FeatureState::Enable => true,
            FeatureState::Disable => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct VkslCompilerFeatures {
    // glsl/spriv stuff
    pub double: FeatureState,

    // vksl specific
    /// Even if we dont do type res for a function, say fuck it and pass the params into SPIR-V and pray for the best
    pub force_unsupported_functions: FeatureState,
}

impl VkslCompilerFeatures {
    pub fn set(&mut self, option: &str, value: bool) -> Result<(), (String, bool)> {
        match option {
            "long_floats" => self.double.try_set(value),
            "force_unsupported_functions" => self.force_unsupported_functions.try_set(value),
            _ => return Err((format!("Unknown optimization: {}", option), false))
        }.map_err(|e| (format!("extension `{option}`: {e}"), true))
    }
}

#[derive(Debug, Clone)]
pub struct VkslCompilerOptions {
    pub input: PathBuf,
    pub output: PathBuf,
    pub include: Vec<PathBuf>,

    pub warnings: VkslCompilerWarningOptions,
    pub optimization: VkslCompilerOptimizationOptions,
    pub features: VkslCompilerFeatures,

    pub emit_ir: bool,
}

impl VkslCompilerOptions {
    pub fn from_args() -> Result<Self, String> {
        Self::parse(std::env::args())
    }

    pub fn parse(mut args: impl Iterator<Item=String>) -> Result<Self, String> {
        let mut options = VkslCompilerOptions {
            input: PathBuf::default(),
            output: PathBuf::default(),
            include: vec![],

            warnings: VkslCompilerWarningOptions::default(),
            optimization: VkslCompilerOptimizationOptions::O0(),
            features: VkslCompilerFeatures::default(),
            emit_ir: false,
        };

        while let Some(arg) = args.next() {
            if arg == "--version" || arg == "-v" {
                println!("VKSL compiler v{}", VERSION)
            }

            if arg.len() >= 2 && &arg[..1] == "-" {
                match &arg[1..2] {
                    "o" if arg.len() == 2 => {
                        if !options.output.as_os_str().is_empty() {
                            return Err("Output file already specified".to_string());
                        }

                        let Some(file) = args.next() else {
                            return Err("Missing output filename after `-o` flag".to_string());
                        };

                        options.output = PathBuf::from(file);
                    }
                    "O" => {
                        match &arg[2..] {
                            "0" => options.optimization = VkslCompilerOptimizationOptions::O0(),
                            "1" => options.optimization = VkslCompilerOptimizationOptions::O1(),
                            "2" => options.optimization = VkslCompilerOptimizationOptions::O2(),
                            "3" => options.optimization = VkslCompilerOptimizationOptions::O3(),
                            "e" => options.optimization = VkslCompilerOptimizationOptions::Oe(),
                            opt => return Err(format!("Unknown optimization level `{opt}`")),
                        }
                    }
                    "f" => {
                        if arg.len() >= 5 && &arg[2..5] == "no-" {
                            options.optimization.set(&arg[5..], false)?
                        } else {
                            options.optimization.set(&arg[2..], true)?;
                        }
                    }
                    "W" => {
                        if arg.len() >= 5 && &arg[2..5] == "no-" {
                            options.warnings.set(&arg[5..], WarningType::Off)?;
                        } else if arg.len() == 7 && &arg[2..7] == "error" {
                            options.warnings.set_error();
                        } else if arg.len() >= 8 && &arg[2..8] == "error=" {
                            options.warnings.set(&arg[8..], WarningType::Error)?
                        } else {
                            options.warnings.set(&arg[2..], WarningType::Warn)?
                        }
                    }
                    "I" => {
                        if arg.len() == 2 {
                            return Err("include param missing path".to_string());
                        }
                        options.include.push(PathBuf::from(&arg[2..]));
                    }
                    "s" if arg.len() == 2 => {
                        options.emit_ir = true;
                    }
                    _ => return Err(format!("Unknown flag: `{arg}`"))
                }
            } else {
                if options.input.as_os_str().is_empty() {
                    options.input = PathBuf::from(arg);
                } else {
                    return Err(format!("Unknown option: `{}`", arg))
                }
            }
        }

        if options.input.as_os_str().is_empty() {
            return Err("Missing input file".to_string());
        }

        if options.output.as_os_str().is_empty() {
            options.output = options.input.with_extension(options.emit_ir.yn("vir", "spv"));
        }

        Ok(options)
    }
}
