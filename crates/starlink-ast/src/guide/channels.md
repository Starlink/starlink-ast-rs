# Saving and Restoring Objects (Channels)

Facilities are provided by the AST library for performing input and output (I/O) with any kind of Object.
This means it is possible to write any Object into various external representations for storage, and then to read these representations back in, so as to restore the original Object.
Typically, an Object would be written by one program and read back in by another.

We refer to "external representations" in the plural because AST is designed to function independently of any particular data storage system.
This means that Objects may need converting into a number of different external representations in order to be compatible with (say) the astronomical data storage system in which they will reside.

In this section, we discuss the basic I/O facilities which support external representations based on a textual format referred to as the AST "native format".
These are implemented using a new kind of Object — a Channel.
We will examine later how to use other representations, based on an XML format or on the use of FITS headers, for storing Objects.
These are implemented using more specialized forms of Channel called XmlChan ([Storing AST Objects as XML](#storing-ast-objects-as-xml-xmlchan)) and FitsChan ([Storing AST Objects in FITS Headers](crate::guide::fitschans)).
Two others, StcsChan ([Reading and writing STC-S descriptions](#reading-and-writing-stc-s-descriptions-stcschans)) and YamlChan ([Reading and writing ASDF WCS descriptions](#reading-and-writing-asdf-wcs-descriptions-yamlchan)), read and write the descriptions of regions and coordinate systems that other software uses.

What every kind of Channel has in common is the [`Channel`](crate::Channel) trait.
The basic Channel, which uses the native format, is a [`NativeChannel`](crate::NativeChannel).

## The Channel Model

The best way to start thinking about a Channel is like a file, and to think of the process of creating a Channel as that of opening a file.
Subsequently, you can read and write Objects *via* the Channel.

This analogy is not quite perfect, however, because a Channel has, in principle, two "files" attached to it.
One is used when reading, and the other when writing.
These are termed the Channel's *source* and *sink* respectively.
In practice, the source and sink may both be the same, in which case the analogy with a file is correct, but this need not always be so.
It is not necessarily so with the basic Channel, as we will now see ([Creating a Channel](#creating-a-channel)).

## Creating a Channel

The process of creating a Channel is straightforward:

```rust
use starlink_ast::NativeChannel;

let channel = NativeChannel::new();
```

A new Channel has no source or sink of its own.
This requests the default behavior, which means that textual input will be read from the program's standard input stream (typically, this means your keyboard) while textual output will go to the standard output stream (typically appearing on your screen).
On UNIX systems, of course, either of these streams can easily be redirected to files.
This default behavior can be changed by giving the Channel a source and a sink ([Reading Objects from Files](#reading-objects-from-files) and [Writing Objects to Files](#writing-objects-to-files)), or by assigning values to the Channel's SinkFile and/or SourceFile attributes.
These attributes specify the paths to text files that are to be used in place of the standard input and output streams.

## Writing Objects to a Channel

The process of saving Objects is very straightforward.
You can simply write any Object to a Channel using [`write`](crate::Channel::write), as follows:

```rust
use starlink_ast::{AnyObject, Channel, NativeChannel};
use starlink_ast::mappings::ZoomMap;

# let mut channel = NativeChannel::with_string_sink();
let object = AnyObject::ZoomMap(ZoomMap::new(2, 5.0)?);
let nobj = channel.write(&object)?;
# assert_eq!(nobj, 1);
# Ok::<(), starlink_ast::error::AstError>(())
```

The Object is given to `write` as an [`AnyObject`](crate::AnyObject), which can hold an Object of any class.
The effect of this will be to produce a textual description of the Object which will appear, by default, on your program's standard output stream.
Any class of Object may be converted into text in this way.

`write` returns a count of the number of Objects written.
Usually, this will be one, unless the Object supplied cannot be represented.
With a basic Channel all Objects can be represented, so a value of one will always be returned unless there has been an error.
We will see later, however, that more specialized forms of Channel may impose restrictions on the kind of Object you can write ([Limitations of Foreign Encodings](crate::guide::foreign_fits#limitations-of-foreign-encodings)).
In such cases, `write` may return zero to indicate that the Object was not acceptable.

## Reading Objects from a Channel

Before discussing the format of the output produced above ([Writing Objects to a Channel](#writing-objects-to-a-channel)), let us consider how to read it back, so as to reconstruct the original Object.
Naturally, we would first need to save the output in a file.
We can do that either by using the SinkFile attribute, or (on UNIX systems), by redirecting standard output to a file using a shell command like:

```text
program1 >file
```

Within a subsequent program, we can read this Object back in by using [`read`](crate::Channel::read), having first created a suitable Channel:

```rust
# use starlink_ast::{Channel, NativeChannel};
# let mut channel = NativeChannel::from_string(" Begin UnitMap\n    Nin = 2\n End UnitMap\n");
let object = channel.read()?;
# assert!(object.is_some());
# Ok::<(), starlink_ast::error::AstError>(())
```

By default, this will read from the standard input stream (the default source for a basic Channel), so we would need to ensure that our second program reads its input from the file in which the Object description is stored.
On UNIX systems, we could again use a shell redirection command such as:

```text
program2 <file
```

Alternatively, we could have assigned a value to the SourceFile attribute before invoking `read`.

## Saving and Restoring Multiple Objects

I/O operations performed on a basic Channel are sequential.
This means that if you write more than one Object to a Channel, each new Object's textual description is simply appended to the previous one.
You can store any number of Objects in this way, subject only to the storage space you have available.

After you read an Object back from a basic Channel, the Channel is "positioned" at the end of that Object's textual description.
If you then perform another read, you will read the next Object's textual description and therefore retrieve the next Object.
This process may be repeated to read each Object in turn.
When there are no more Objects to be read, `read` will return `None` to indicate an *end-of-file*.

```rust
use starlink_ast::mappings::{UnitMap, ZoomMap};
use starlink_ast::{AnyObject, Channel, NativeChannel};

let mut out = NativeChannel::with_string_sink();
out.write(&AnyObject::ZoomMap(ZoomMap::new(2, 5.0)?))?;
out.write(&AnyObject::UnitMap(UnitMap::new(3).unwrap()))?;

let mut input = NativeChannel::from_string(&out.into_string());
while let Some(object) = input.read()? {
    println!("read a {}", object.class_name());
}
# Ok::<(), starlink_ast::error::AstError>(())
```

## Validating Input

The Object returned by `read` ([Reading Objects from a Channel](#reading-objects-from-a-channel)) could be of any class — this is determined entirely by the external data being read.
If it is necessary to test for any kind of Frame, this may be done with [`as_frame`](crate::AnyObject::as_frame), which gives the Object as a Frame if it is one:

```rust
# use starlink_ast::frames::{SkyFrame, SkySystem};
# use starlink_ast::AnyObject;
# let object = AnyObject::SkyFrame(SkyFrame::new(SkySystem::Fk5));
let ok = object.as_frame().is_some();
# assert!(ok);
```

Note, however, that this will accept any Frame, so would be equally happy with a basic Frame or a SkyFrame.
An alternative validation strategy would be to ask for one particular class, by converting the Object to it with `try_from`, which fails for any other class:

```rust
use starlink_ast::frames::BasicFrame;
# use starlink_ast::frames::{SkyFrame, SkySystem};
# use starlink_ast::AnyObject;
# let object = AnyObject::SkyFrame(SkyFrame::new(SkySystem::Fk5));

let ok = BasicFrame::try_from(object).is_ok();
# assert!(!ok);
```

This would only accept a basic Frame and would reject a SkyFrame.
The class of the Object, as a string, is given by [`class_name`](crate::AnyObject::class_name).

## Storing an ID String with an Object

Occasionally, you may want to store a number of Objects and later retrieve them and use each for a different purpose.
If the Objects are of the same class, you cannot use the class to distinguish them when you read them back (*c.f.* [Validating Input](#validating-input)).
Although relying on the order in which they are stored is a possible solution, this becomes complicated if some of the Objects are optional and may not always be present.
It also makes extending your data format in future more difficult.

To help with this, every AST Object has an ID attribute and an Ident attribute, both of which allow you, in effect, to attach a textual identification label to it.
You simply set the ID or Ident attribute before writing the Object:

```rust
use starlink_ast::frames::{Frame, SkyFrame, SkySystem};
use starlink_ast::{AnyObject, Channel, NativeChannel};

# let mut channel = NativeChannel::with_string_sink();
let mut skyframe = SkyFrame::new(SkySystem::Fk5);
skyframe.set_id("Calibration")?;
let nobj = channel.write(&AnyObject::SkyFrame(skyframe))?;
# let text = channel.into_string();
# let mut channel = NativeChannel::from_string(&text);
# let object = channel.read()?.unwrap();
# assert_eq!(object.as_frame().unwrap().id(), "Calibration");
# Ok::<(), starlink_ast::error::AstError>(())
```

You can then test its value after you read the Object back:

```rust
# use starlink_ast::frames::{Frame, SkyFrame, SkySystem};
# use starlink_ast::{AnyObject, Channel, NativeChannel};
# let mut skyframe = SkyFrame::new(SkySystem::Fk5);
# skyframe.set_id("Calibration")?;
# let mut out = NativeChannel::with_string_sink();
# out.write(&AnyObject::SkyFrame(skyframe))?;
# let mut channel = NativeChannel::from_string(&out.into_string());
let object = channel.read()?.expect("an Object");
if object.as_frame().is_some_and(|frame| frame.id() == "Calibration") {
    // <the Calibration Object has been read>
} else {
    // <some other Object has been read>
#   unreachable!();
}
# Ok::<(), starlink_ast::error::AstError>(())
```

The only difference between the ID and Ident attributes is that the ID attribute is unique to a particular Object and is lost if, for example, you make a copy of the Object.
The Ident attribute, on the other hand, is transferred to the new Object when a copy is made.
Consequently, it is safest to set the value of the ID attribute immediately before you perform the write.

## The Textual Output Format

Let us now examine the format of the textual output produced by writing an Object to a basic Channel ([Writing Objects to a Channel](#writing-objects-to-a-channel)).
To give a concrete example, suppose the Object in question is a SkyFrame, written out as follows:

```rust
use starlink_ast::frames::{SkyFrame, SkySystem};
use starlink_ast::{AnyObject, Channel, NativeChannel};

# let mut channel = NativeChannel::with_string_sink();
let mut skyframe = SkyFrame::new(SkySystem::Fk4NoE);
skyframe.set_epoch_year(1958.0);
let nobj = channel.write(&AnyObject::SkyFrame(skyframe))?;
# assert!(channel.into_string().contains("    Epoch = 1958 \t# Besselian epoch of observation\n"));
# Ok::<(), starlink_ast::error::AstError>(())
```

The output should then look like the following:

```text
 Begin SkyFrame 	# Description of celestial coordinate system
#   Title = "FK4 equatorial coordinates; no E-terms; mean equinox B1950.0; epoch B1958.0" 	# Title of coordinate system
    Naxes = 2 	# Number of coordinate axes
#   Domain = "SKY" 	# Coordinate system domain
    Epoch = 1958 	# Besselian epoch of observation
#   Lbl1 = "Right ascension" 	# Label for axis 1
#   Lbl2 = "Declination" 	# Label for axis 2
    System = "FK4-NO-E" 	# Coordinate system type
#   Uni1 = "hh:mm:ss.s" 	# Units for axis 1
#   Uni2 = "ddd:mm:ss" 	# Units for axis 2
#   Dir1 = 0 	# Plot axis 1 in reverse direction
#   Bot2 = -1.5707963267948966 	# Lowest legal axis value
#   Top2 = 1.5707963267948966 	# Highest legal axis value
    Ax1 = 	# Axis number 1
       Begin SkyAxis 	# Celestial coordinate axis
       End SkyAxis
    Ax2 = 	# Axis number 2
       Begin SkyAxis 	# Celestial coordinate axis
       End SkyAxis
 IsA Frame 	# Coordinate system description
#   SkyTol = 0.001 	# Smallest significant separation [arc-sec]
#   Eqnox = 1950 	# Besselian epoch of mean equinox
 End SkyFrame
```

You will notice that this output is designed both for a human reader, in that it is formatted, and also to be read back by a computer in order to reconstruct the SkyFrame.
In fact, this is precisely the way that `show` works ([Displaying Objects](crate::guide::objects#displaying-objects)), this method being roughly equivalent to writing the Object to a new basic Channel.

Some lines of the output start with a "#" comment character, which turns the rest of the line into a comment.
These lines will be ignored when read back in by `read`.
They typically contain default values, or values that can be derived in some way from the other data present, so that they do not actually need to be stored in order to reconstruct the original Object.
They are provided purely for human information.
The same comment character is also used to append explanatory comments to most output lines.

It is not sensible to attempt a complete description of this output format because every class of Object is potentially different and each can define how its own data should be represented.
However, there are some basic rules, which mean that the following common features will usually be present:

1. Each Object is delimited by matching "Begin" and "End" lines, which also identify the class of Object involved.
2. Within each Object description, data values are represented by a simple "keyword = value" syntax, with one value to a line.
3. Lines beginning "IsA" are used to mark the divisions between data belonging to different levels in the class hierarchy.
   Thus, "IsA Frame" marks the end of data associated with the Frame class and the start of data associated with some more specialized class (a SkyFrame in the above example).
   "IsA" lines may be omitted if associated data values are absent and no confusion arises.
4. Objects may contain other Objects as data.
   This is indicated by an absent value, with the description of the data Object following on subsequent lines.
5. Indentation is used to clarify the overall structure.

Beyond these general principles, the best guide to what a particular line of output represents will generally be the comment which accompanies it together with a general knowledge of the class of Object being described.

## Controlling the Amount of Output

It is not always necessary for the output from `write` ([Writing Objects to a Channel](#writing-objects-to-a-channel)) to be human-readable, so a Channel has attributes that allow the amount of detail in the output to be controlled.
The attributes every Channel has are held in its [`ChannelConfig`](crate::ChannelConfig), reached through [`config_mut`](crate::Channel::config_mut).

The first of these is the attribute Full ([`set_full`](crate::ChannelConfig::set_full)), which controls the extent to which optional, commented out, output lines are produced.
By default, Full is [`Full::Standard`](crate::Full::Standard), and this results in the standard style of output ([The Textual Output Format](#the-textual-output-format)) where default values that may be helpful to humans are included.
To suppress these optional lines, Full should be set to [`Full::Minimal`](crate::Full::Minimal):

```rust
# use starlink_ast::frames::{SkyFrame, SkySystem};
# use starlink_ast::{AnyObject, Channel, Full, NativeChannel};
# let mut skyframe = SkyFrame::new(SkySystem::Fk4NoE);
# skyframe.set_epoch_year(1958.0);
# let mut channel = NativeChannel::with_string_sink();
channel.config_mut().set_full(Full::Minimal);
channel.write(&AnyObject::SkyFrame(skyframe))?;
# assert!(!channel.into_string().contains("#   "));
# Ok::<(), starlink_ast::error::AstError>(())
```

This would result in output containing only the essential information, such as:

```text
 Begin SkyFrame 	# Description of celestial coordinate system
    Naxes = 2 	# Number of coordinate axes
    Epoch = 1958 	# Besselian epoch of observation
    System = "FK4-NO-E" 	# Coordinate system type
    Ax1 = 	# Axis number 1
       Begin SkyAxis 	# Celestial coordinate axis
       End SkyAxis
    Ax2 = 	# Axis number 2
       Begin SkyAxis 	# Celestial coordinate axis
       End SkyAxis
 IsA Frame 	# Coordinate system description
 End SkyFrame
```

In contrast, setting Full to [`Full::Maximum`](crate::Full::Maximum) will result in additional output lines which will reveal every last detail of the Object's construction.
Often this will be rather more than you want, especially for more complex Objects, but it can sometimes help when debugging programs.
At this level of detail, a SkyFrame's description also lists, as comments, every attribute it shares with all Mappings and Frames, and every attribute of each of its axes.

## Controlling Commenting

Another way of controlling output from a Channel is *via* the boolean Comment attribute ([`set_comment`](crate::ChannelConfig::set_comment)), which controls whether comments are appended to describe the purpose of each value.
Comment is `true` by default but, if set to `false`, will suppress these comments.
This is normally appropriate only if you wish to minimize the amount of output, for example:

```rust
# use starlink_ast::frames::{SkyFrame, SkySystem};
# use starlink_ast::{AnyObject, Channel, Full, NativeChannel};
# let mut skyframe = SkyFrame::new(SkySystem::Fk4NoE);
# skyframe.set_epoch_year(1958.0);
# let mut channel = NativeChannel::with_string_sink();
channel.config_mut().set_full(Full::Minimal);
channel.config_mut().set_comment(false);
let nobj = channel.write(&AnyObject::SkyFrame(skyframe))?;
# assert!(!channel.into_string().contains('#'));
# Ok::<(), starlink_ast::error::AstError>(())
```

might result in the following more compact output:

```text
 Begin SkyFrame
    Naxes = 2
    Epoch = 1958
    System = "FK4-NO-E"
    Ax1 =
       Begin SkyAxis
       End SkyAxis
    Ax2 =
       Begin SkyAxis
       End SkyAxis
 IsA Frame
 End SkyFrame
```

## Editing Textual Output

The safest advice about editing the textual output from `write` (or `show`) is "don't!" — unless you know what you are doing.

Having given that warning, however, it is sometimes possible to make changes to the text, or even to write entire Object descriptions from scratch, and to read the results back in to construct new Objects.
Normally, simple changes to numerical values are safest, but be aware that this is a back door method of creating Objects, so you are on your own!
There are a number of potential pitfalls.
In particular:

- `read` is intended for retrieving data written by `write` and not for reading data input by humans.
  As such, the data validation provided is very limited and is certainly not foolproof.
  This makes it quite easy to construct Objects that are internally inconsistent by this means.
  In contrast, the normal programming interface incorporates numerous checks designed to make it impossible to construct invalid Objects.
  You should not necessarily think you have found a bug if your changes to an Object's textual description fail to produce the results you expected!
- In many instances the names associated with values in textual output will correspond with Object attributes.
  Sometimes, however, these names may differ from the attribute name.
  This is mainly because of length restrictions imposed by other common external formats, such as FITS headers.
  Some of the names used do not correspond with attributes at all.
- It is safest to change single numerical or string values.
  Beware of changing the size or shape of Objects (*e.g.* the number of axes in a Frame).
  Often, these values must match others stored elsewhere within the Object and changing them in a haphazard fashion will not produce useful results.
- Be wary about un-commenting default values.
  Sometimes this will work, but often these values are derived from other Objects stored more deeply in the structure and the proper place to insert a new value is not where the default itself appears.

## Mixing Objects with other Text

By default, when you use `read` to read from a basic Channel ([Reading Objects from a Channel](#reading-objects-from-a-channel)), it is assumed that you are reading a stream of text containing only AST Objects, which follow each other end-to-end.
If any extraneous input data are encountered which do not appear to form part of the textual description of an Object, then an error will result.
In particular, the first input line must identify the start of an Object description, so you cannot start reading half way through an Object.

Sometimes, however, you may want to store AST Object descriptions intermixed with other textual data.
You can do this by setting the Channel's boolean Skip attribute ([`set_skip`](crate::ChannelConfig::set_skip)) to `true`.
This will cause every read to skip over extraneous data until the start of a new AST Object description, if any, is found.
So long as your other data do not mimic the appearance of an AST Object description, the two sets of data can co-exist.

For example, by setting Skip to `true`, the following complete program will read all the AST Objects whose descriptions appear in a text file, ignoring the other text.
`show` is used to display those found:

```rust,no_run
// no_run: reads its input from a file named on the command line.
use starlink_ast::{Channel, NativeChannel};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("give a file name")?;
    let mut channel = NativeChannel::from_file(Path::new(&path))?;
    channel.config_mut().set_skip(true);
    while let Some(object) = channel.read()? {
        object.show()?;
    }
    Ok(())
}
```

```rust
# use starlink_ast::{Channel, NativeChannel};
let text = "Some other text\n Begin UnitMap\n    Nin = 2\n End UnitMap\nmore text\n";

let mut channel = NativeChannel::from_string(text);
assert!(channel.read().is_err());

let mut channel = NativeChannel::from_string(text);
channel.config_mut().set_skip(true);
assert_eq!(channel.read()?.expect("one Object").class_name(), "UnitMap");
assert!(channel.read()?.is_none());
# Ok::<(), starlink_ast::error::AstError>(())
```

## Reading Objects from Files

Thus far, we have only considered the default behavior of a Channel in reading and writing Objects through a program's standard input and output streams.
We will now consider how to access Objects stored in files more directly.

The simple approach is to use [`NativeChannel::from_file`](crate::NativeChannel::from_file), which makes a Channel whose source is a file.
For instance, the following will read a pair of Objects from a text file called "fred.txt":

```rust,no_run
// no_run: reads a file that the example does not create.
use starlink_ast::{Channel, NativeChannel};
use std::path::Path;

let mut channel = NativeChannel::from_file(Path::new("fred.txt"))?;
let obj1 = channel.read()?;
let obj2 = channel.read()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

The file is closed when the Channel is dropped.
Alternatively, the SourceFile attribute ([`set_source_file`](crate::NativeChannel::set_source_file)) names a file to read from in place of the Channel's source; clearing it closes the file.

More generally, a Channel reads its text from a *source*, any value that implements the [`Source`](crate::Source) trait, given to it with [`set_source`](crate::NativeChannel::set_source).
A source has one method, which returns the next line of text, or `None` when there is no more input.
The library provides [`FileSource`](crate::FileSource) and [`StringSource`](crate::StringSource), but you may write your own to read from anywhere text can be kept.
Consider the following simple source, which reads lines from any buffered reader:

```rust
use starlink_ast::Source;
use std::io::BufRead;

struct LineSource<R: BufRead + Send>(R);

impl<R: BufRead + Send> Source for LineSource<R> {
    fn read_line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.0.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_string()),
        }
    }
}
# use starlink_ast::{Channel, NativeChannel};
# let text = " Begin UnitMap\n    Nin = 2\n End UnitMap\n";
# let mut channel = NativeChannel::new();
# channel.set_source(Box::new(LineSource(std::io::Cursor::new(text))));
# assert!(channel.read()?.is_some());
# Ok::<(), starlink_ast::error::AstError>(())
```

We give the Channel a `LineSource` before reading an Object from it:

```rust,no_run
// no_run: reads a file that the example does not create.
# use starlink_ast::Source;
# use std::io::BufRead;
# struct LineSource<R: BufRead + Send>(R);
# impl<R: BufRead + Send> Source for LineSource<R> {
#     fn read_line(&mut self) -> Option<String> { None }
# }
use starlink_ast::{Channel, NativeChannel};
use std::fs::File;
use std::io::BufReader;

let input = BufReader::new(File::open("infile.ast")?);
let mut channel = NativeChannel::new();
channel.set_source(Box::new(LineSource(input)));
let object = channel.read()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

When we read an Object from this Channel with `read`, the source will be called to obtain the textual data from the file, the end-of-file being detected when it returns `None`.

Note, if a value is set for the SourceFile attribute, `read` will ignore the Channel's source.

## Writing Objects to Files

As for reading, writing Objects to files can be done in two different ways.
Again, the simple approach is to use [`NativeChannel::to_file`](crate::NativeChannel::to_file), which makes a Channel whose sink is a file.
For instance, the following will write a pair of Objects to a text file called "fred.txt":

```rust,no_run
// no_run: writes a file.
use starlink_ast::mappings::{UnitMap, ZoomMap};
use starlink_ast::{AnyObject, Channel, NativeChannel};
use std::path::Path;

let mut channel = NativeChannel::to_file(Path::new("fred.txt"))?;
let nobj = channel.write(&AnyObject::ZoomMap(ZoomMap::new(2, 5.0)?))?;
let nobj = channel.write(&AnyObject::UnitMap(UnitMap::new(2).unwrap()))?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

The file is closed when the Channel is dropped.
Alternatively, the SinkFile attribute ([`set_sink_file`](crate::NativeChannel::set_sink_file)) names a file to write to in place of the Channel's sink; clearing it closes the file.

More generally, a Channel writes its text to a *sink*, any value that implements the [`Sink`](crate::Sink) trait, given to it with [`set_sink`](crate::NativeChannel::set_sink).
A sink has one method, which is given each line of output text in turn, without a newline:

```rust
use starlink_ast::Sink;
use std::io::Write;

struct LineSink<W: Write + Send>(W);

impl<W: Write + Send> Sink for LineSink<W> {
    fn write_line(&mut self, line: &str) {
        let _ = writeln!(self.0, "{line}");
    }
}
# use starlink_ast::{AnyObject, Channel, NativeChannel};
# use starlink_ast::mappings::UnitMap;
# let mut channel = NativeChannel::new();
# channel.set_sink(Box::new(LineSink(Vec::new())));
# channel.write(&AnyObject::UnitMap(UnitMap::new(2).unwrap()))?;
# Ok::<(), starlink_ast::error::AstError>(())
```

Note that we must supply the final newline character ourselves.
The library provides [`FileSink`](crate::FileSink) and [`StringSink`](crate::StringSink).

Note that we can give a Channel a source and/or a sink, and that these may use either the same file, or different files according to whether we are reading or writing.
AST has no knowledge of the underlying file system, nor of file positioning.
It just reads and writes sequentially.
If you wish, for example, to reposition a file at the beginning in between reads and writes, then this can be done directly (and completely independently of AST).

Note, if a value is set for the SinkFile attribute, `write` will ignore the Channel's sink.

## Reading and Writing Objects to other Places

It should be obvious from the above ([Reading Objects from Files](#reading-objects-from-files) and [Writing Objects to Files](#writing-objects-to-files)) that a Channel's source and sink provide a flexible means of intercepting textual data that describes AST Objects as it flows in and out of your program.
In fact, you might like to regard a Channel simply as a filter for converting AST Objects to and from a stream of text which is then handled by your source and sink, where the real I/O occurs.

This gives you the ability to store AST Objects in virtually any data system, so long as you can convert a stream of text into something that can be stored (it need no longer be text) and retrieve it again.
There is generally no need to retain comments.
Other possibilities, such as inter-process and network communication, could also be implemented *via* sources and sinks in basically the same way.

For text held in memory, [`NativeChannel::from_string`](crate::NativeChannel::from_string) and [`NativeChannel::with_string_sink`](crate::NativeChannel::with_string_sink) read from and write to a string, and [`from_native_string`](crate::from_native_string) reads one Object from a string directly.

## Storing AST Objects as XML (XmlChan)

[XML](http://www.w3.org/XML/) is fast becoming the standard format for passing structured data around the internet, and much general purpose software has been written for tasks such as the parsing, editing, display and transformation of XML data.
The [`XmlChan`](crate::XmlChan) (a specialized form of Channel) provides facilities for storing AST Objects externally in the form of XML documents, thus allowing such software to be used.
For further details, see the full description of the [`xmlchan`](crate::channel::xmlchan) module.

The primary XML format used by an XmlChan is a fairly close transliteration of the AST native format produced by the basic Channel.
Currently, there is no DTD or schema defining the structure of data produced in this format by an XmlChan.
The following is a native AST representation of a simple 1-D Frame (including comments and with the Full attribute set to `Full::Standard` so that some default attribute values are included as extra comments):

```text
 Begin Frame 	# Coordinate system description
#   Title = "1-d coordinate system" 	# Title of coordinate system
    Naxes = 1 	# Number of coordinate axes
    Domain = "SCREEN" 	# Coordinate system domain
#   Lbl1 = "Axis 1" 	# Label for axis 1
#   Uni1 = "cm" 	# Units for axis 1
    Ax1 = 	# Axis number 1
       Begin Axis 	# Coordinate axis
          Unit = "cm" 	# Axis units
       End Axis
 End Frame
```

Here the same Frame is written through an XmlChan with the [Indent](crate::ChannelConfig::set_indent), [Comment](crate::ChannelConfig::set_comment) and [Full](crate::ChannelConfig::set_full) attributes set, and read back again:

```rust
use starlink_ast::frames::{BasicFrameBuilder, Frame};
use starlink_ast::{AnyObject, Channel, Full, XmlChan};

let frame = BasicFrameBuilder::new(1).domain("SCREEN").unit(1, "cm").build()?;

let mut output = XmlChan::with_string_sink();
output.config_mut().set_indent(1);
output.config_mut().set_comment(true);
output.config_mut().set_full(Full::Standard);
output.write(&AnyObject::BasicFrame(frame))?;
let text = output.into_string();
# let expected = r#"<Frame xmlns="http://www.starlink.ac.uk/ast/xml/">
#    <!--Coordinate system description-->
#    <_attribute name="Title" value="1-d coordinate system" desc="Title of coordinate system" default="true"/>
#    <_attribute name="Naxes" value="1" desc="Number of coordinate axes"/>
#    <_attribute name="Domain" value="SCREEN" desc="Coordinate system domain"/>
#    <_attribute name="Lbl1" value="Axis 1" desc="Label for axis 1" default="true"/>
#    <_attribute name="Uni1" value="cm" desc="Units for axis 1" default="true"/>
#    <Axis label="Ax1" desc="Axis number 1">
#       <!--Coordinate axis-->
#       <_attribute name="Unit" value="cm" desc="Axis units"/>
#    </Axis>
# </Frame>
# "#;
# assert_eq!(text, expected);

let mut input = XmlChan::from_string(&text);
let object = input.read()?.expect("the text describes an Object");
assert_eq!(object.as_frame().unwrap().domain(), "SCREEN");
# Ok::<(), starlink_ast::error::AstError>(())
```

The XmlChan output is:

```xml
<Frame xmlns="http://www.starlink.ac.uk/ast/xml/">
   <!--Coordinate system description-->
   <_attribute name="Title" value="1-d coordinate system" desc="Title of coordinate system" default="true"/>
   <_attribute name="Naxes" value="1" desc="Number of coordinate axes"/>
   <_attribute name="Domain" value="SCREEN" desc="Coordinate system domain"/>
   <_attribute name="Lbl1" value="Axis 1" desc="Label for axis 1" default="true"/>
   <_attribute name="Uni1" value="cm" desc="Units for axis 1" default="true"/>
   <Axis label="Ax1" desc="Axis number 1">
      <!--Coordinate axis-->
      <_attribute name="Unit" value="cm" desc="Axis units"/>
   </Axis>
</Frame>
```

Notes:

1. The AST class name is used as the name for an XML element which contains a description of an AST Object.
2. AST attributes are described by XML elements with the name `_attribute`.
   Unfortunately, the word "attribute" is also used by XML to refer to a "name=value" pair within an element start tag.
   So for instance, the "Title" attribute of the AST Frame is described within an XML element with name `_attribute` in which the XML attribute "name" has the value "Title", and the XML attribute "value" has the value "1-d coordinate system".
   The moral is always to be clear about the context (AST or XML) in which the word *attribute* is being used!
3. The XML includes comments both as XML attributes with the name "desc", and as separate comment tags.
   The description of each class is a comment tag, the first thing inside the element of its Object, and the comment on each value, or on each Object held within another, is its "desc" attribute.
4. Elements which describe default values are identified by the fact that they have an XML attribute called "default" set to the value "true".
   These elements are ignored when being read back into an XmlChan.
5. The outer-most XML element of an AST Object will set the default namespace to `http://www.starlink.ac.uk/ast/xml/` ([`XMLNS`](crate::channel::xmlchan::XMLNS)) which will be inherited by all nested elements.

This is the XmlChan's NATIVE format.
If its [XmlFormat](crate::XmlChan::set_xml_format) attribute is set to [QUOTED](crate::XmlFormat::Quoted), each element describing a string value also has an XML attribute "quoted" set to "true", so that the native text can be recovered from the XML by putting those values in quotes.

An XmlChan changes the default values of the Comment, Full and Indent attributes (inherited from the base Channel) to `false`, [`Full::Minimal`](crate::Full::Minimal) and zero, resulting in terse output by default.
With the default values for Comment and Full, and Indent set to 1 to lay the XML out over lines, the above XML is reduced to the following:

```xml
<Frame xmlns="http://www.starlink.ac.uk/ast/xml/">
   <_attribute name="Naxes" value="1"/>
   <_attribute name="Domain" value="SCREEN"/>
   <Axis label="Ax1">
      <_attribute name="Unit" value="cm"/>
   </Axis>
</Frame>
```

With Indent also left at its default, the whole description is written as a single line:

```xml
<Frame xmlns="http://www.starlink.ac.uk/ast/xml/"><_attribute name="Naxes" value="1"/><_attribute name="Domain" value="SCREEN"/><Axis label="Ax1"><_attribute name="Unit" value="cm"/></Axis></Frame>
```

An XmlChan uses the [Skip](crate::ChannelConfig::set_skip) attribute very similarly to the basic Channel.
If Skip is false (the default) then an error will be reported if the text supplied by the source does not begin with an AST Object.
If Skip is true, then initial text is skipped over without error until the start of an AST Object is found.
This allows an AST Object to be located within a larger XML document.
Character data that is not white space before the first element is an error, [`ErrorCode::Xmlcm`](crate::error::ErrorCode::Xmlcm), whatever Skip says, as XML allows no such text outside every element; with Skip true it is the elements, and the text inside them, that are skipped over.

### Reading IVOA Space-Time-Coordinates XML (STC-X) Descriptions

An XmlChan can also read (but not write) XML documents that use a restricted subset of an early draft (V1.20) of the IVOA Space-Time-Coordinates XML (STC-X) system.
The version of STC-X finally adopted by the IVOA differs in several significant respects from V1.20, and so this support is mainly of historical interest.
AST also supports the alternative "STC-S" linear string description of the STC model (see [Reading and writing STC-S descriptions (StcsChans)](#reading-and-writing-stc-s-descriptions-stcschans)).

STC-X V1.20 is documented at <http://www.ivoa.net/Documents/WD/STC/STC-20050225.html>, and the current version is documented at <http://www.ivoa.net/Documents/latest/STC-X.html>.

When an STC-X document is read using an XmlChan, the read produces an Object of one of the Stc classes, each of which is a Region: an [`StcSearchLocation`](crate::regions::StcSearchLocation), [`StcResourceProfile`](crate::regions::StcResourceProfile), [`StcCatalogEntryLocation`](crate::regions::StcCatalogEntryLocation) or [`StcObsDataLocation`](crate::regions::StcObsDataLocation).
An element in an IVOA namespace makes the format of the document read [IVOA](crate::XmlFormat::Ivoa).
For example, this document describes a box on the sky, and reads to an `StcResourceProfile` whose Ident is the ID of its `AstroCoordArea`:

```rust
use starlink_ast::frames::Frame;
use starlink_ast::{AnyObject, Channel, XmlChan, XmlFormat};

let text = r#"<STCResourceProfile xmlns="http://www.ivoa.net/xml/STC/stc-v1.20.xsd"
        xmlns:reg="http://www.ivoa.net/xml/STC/STCregion/v1.20">
        <AstroCoordSystem ID="ICRS-TT-CXO">
                <SpaceFrame>
                        <Name>Space</Name>
                        <GALACTIC_II/>
                        <TOPOCENTER/>
                        <SPHERICAL coord_naxes="2"/>
                </SpaceFrame>
        </AstroCoordSystem>
        <AstroCoordArea ID="AllSky-CXO" coord_system_id="ICRS-TT-CXO">
                <Region>
                       <reg:Box unit="deg">
                          <reg:Center>143.0 42.0</reg:Center>
                          <reg:Size>1.0 1.0</reg:Size>
                       </reg:Box>
                </Region>
        </AstroCoordArea>
</STCResourceProfile>
"#;
let mut chan = XmlChan::from_string(text);
let object = chan.read()?.expect("the document describes an Object");
let AnyObject::StcResourceProfile(stc) = object else {
    panic!("not an StcResourceProfile");
};
assert_eq!(stc.ident(), "AllSky-CXO");
assert_eq!(stc.region_class(), "Polygon");
assert_eq!(chan.xml_format(), XmlFormat::Ivoa);
# Ok::<(), starlink_ast::error::AstError>(())
```

See the [`xmlchan`](crate::channel::xmlchan) module and the [XmlFormat](crate::XmlChan::xml_format) attribute for further details.

Unlike the C library, which reads a document in any IVOA namespace as V1.20, an XmlChan refuses a document whose namespace is that of STC-X 1.30, the schema of the adopted standard, with [`ErrorCode::Badin`](crate::error::ErrorCode::Badin) and a message naming the namespace, rather than reading it with the V1.20 rules until some element differs.
The refusal applies when the format is IVOA, whether set or taken from the document; with XmlFormat set to NATIVE or QUOTED, such an element is read as a description in that format instead.

## Reading and writing STC-S descriptions (StcsChans)

The [`StcsChan`](crate::StcsChan) provides facilities for reading and writing IVOA "STC-S" descriptions.
STC-S (see <http://www.ivoa.net/Documents/latest/STC-S.html>) is a linear string syntax that allows simple specification of the STC metadata describing a region in an astronomical coordinate system.
AST supports a subset of the STC-S specification, allowing an STC-S description of a region within an AST-supported astronomical coordinate system to be converted into an equivalent AST Region object, and vice-versa.
For further details, see the full description of the [`StcsChan`](crate::channel::stcschan) module.

A StcsChan is used like any other Channel.
Here a description of a time interval, a circle on the sky, a spectral position and a range of velocities in the redshift sub-phrase is read from a string, which by default gives the Region the description covers, and the Region is then written out again as STC-S:

```rust
use starlink_ast::{Channel, StcsChan};

let text = "\
TimeInterval TT GEOCENTER
1996-01-01T00:00:00 1996-01-01T00:30:00
Time MJD 50814.0 Error 1.2
Resolution 0.8 PixSize 1024.0
Circle ICRS GEOCENTER 179.0 -11.5 0.5
Position 179.0 -11.5 Error 0.000889
Resolution 0.001778 Size 0.000333 0.000278
PixSize 0.000083 0.000083
Spectral BARYCENTER 1420.4 unit MHz
Resolution 10.0
RedshiftInterval BARYCENTER VELOCITY OPTICAL
200.0 2300.0 Redshift 300.0
Resolution 0.7 PixSize 0.3
";

let mut input = StcsChan::from_string(text);
let region = input.read()?.expect("the description covers a Region");
assert_eq!(
    input.warning_texts(),
    [
        "AST only supports topocentric time frames, so 'TOPOCENTER' will be used in place of 'GEOCENTER'.",
        "AST only supports topocentric sky frames, so 'TOPOCENTER' will be used in place of 'GEOCENTER'.",
    ]
);

let mut output = StcsChan::with_string_sink();
assert_eq!(output.write(&region)?, 1);
assert_eq!(
    output.into_string(),
    "TimeInterval TT TOPOCENTER 1996-01-01T00:00:00.0 1996-01-01T00:30:00.0 Error 1.2 \
     Circle ICRS TOPOCENTER 179 -11.5 0.5 Error 0.000889 0.0008890014 \
     Spectral BARYCENTER 1420.4 unit MHz \
     RedshiftInterval BARYCENTER VELOCITY OPTICAL 200 2300 \n"
);
# Ok::<(), starlink_ast::error::AstError>(())
```

The Region read is a Prism that joins the Region of each sub-phrase, here a range of times, a Circle on the sky, a single frequency and the range of velocities in the redshift sub-phrase, each in a Frame of its own kind, and it can be used like any other Region.
AST represents only topocentric time and sky frames, so the reference positions of those two sub-phrases are replaced, and the read reports each replacement as a warning, which [`warning_texts`](crate::Channel::warning_texts) lists and [`warnings`](crate::Channel::warnings) returns as a KeyMap.
The write describes the Region alone, so the positions, resolutions and sizes of the original description are not in its output, while the errors are, as the uncertainties of the Regions.
To keep them, set the [StcsCoords](crate::StcsChan::set_stcs_coords) and [StcsProps](crate::StcsChan::set_stcs_props) attributes before the read, which then returns a KeyMap holding the Region, the positions and the properties, and write that KeyMap.

By default the description is written as a single line, which ends in a space.
Setting the Channel's [Indent](crate::ChannelConfig::set_indent) attribute to a non-zero value lays it out over lines of [StcsLength](crate::StcsChan::set_stcs_length) characters instead, where the values allow it, each sub-phrase starting a new line.

## Reading and writing ASDF WCS descriptions (YamlChan)

The [`YamlChan`](crate::YamlChan) reads and writes the description of a coordinate system as the YAML of an ASDF file, the format in which GWCS stores a WCS.
The SUN/211 text this guide is ported from has no section on it.
A read gives the FrameSet that the first `wcs` object of the document describes, the frames of its steps being the Frames of the FrameSet and the transforms between them its Mappings.
A write gives the ASDF document of a FrameSet, a Frame or a Mapping, as the C library writes it, and returns 1, or writes nothing and returns 0 for an Object ASDF cannot describe; the module documentation describes what is written.
A YamlChan whose [YamlEncoding](crate::YamlChan::set_yaml_encoding) is the AST Native encoding writes any Object as the YAML form of its Native dump, and reads such a document back to the Object; a document whose tags are AST tags is read in that encoding when YamlEncoding is not set.
A document beyond the limits of the [`constants`](crate::constants) module is refused with [`ErrorCode::Yaml`](crate::error::ErrorCode::Yaml).
The [`yamlchan`](crate::channel::yamlchan) module lists the ASDF classes that are read.

The `wcs` must be an entry of the document's top-level mapping, or an element of an entry that is a sequence of mappings.
Here a document with a detector frame and an ICRS frame, joined by an identity transform, is read from a string:

```rust
use starlink_ast::frames::Frame;
use starlink_ast::mappings::Mapping;
use starlink_ast::{AnyObject, Channel, YamlChan};

let text = "\
%YAML 1.1
%TAG ! tag:stsci.edu:asdf/
--- !core/asdf-1.1.0
wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>
  name: detector-to-sky
  steps:
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/frame2d-1.2.0>
      axes_names: [x, y]
      name: detector
    transform: !transform/identity-1.2.0 {n_dims: 2}
  - !<tag:stsci.edu:gwcs/step-1.3.0>
    frame: !<tag:stsci.edu:gwcs/celestial_frame-1.2.0>
      axis_physical_types: [pos.eq.ra, pos.eq.dec]
      reference_frame: !<tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0>
        frame_attributes: {}
      unit: [deg, deg]
    transform: null
...
";

let mut channel = YamlChan::from_string(text);
let Some(AnyObject::FrameSet(wcs)) = channel.read()? else {
    panic!("the document describes a FrameSet");
};
assert_eq!(Frame::id(&wcs), "detector-to-sky");
let (lon, lat) = wcs.tran2(&[180.0], &[45.0], true)?;
assert!((lon[0] - std::f64::consts::PI).abs() < 1e-12);
assert!((lat[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
# Ok::<(), starlink_ast::error::AstError>(())
```

To read an ASDF file, give the YamlChan the file with [`YamlChan::from_file`](crate::YamlChan::from_file); a read stops once the first `wcs` has been read, so nothing after it, the binary blocks that follow the YAML included, is read.

A FrameSet is written as a `wcs` of the Frames on the path from its base Frame to its current Frame, and that document reads back as a FrameSet that transforms points as the one written does.
Here a FrameSet from pixel coordinates to ICRS, through a TAN projection, is written to a string and read back:

```rust
use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame, SkySystem};
use starlink_ast::mappings::{Mapping, WcsMap, WcsProjection, ZoomMap};
use starlink_ast::{AnyObject, Channel, YamlChan};

// Pixel offsets in radians, through an inverted TAN projection, to ICRS.
let mut tan = WcsMap::new(2, WcsProjection::Tan, 1, 2)?;
tan.invert();
let pixel_to_sky = ZoomMap::new(2, 1e-5)?.then(Box::new(tan))?;
let pixel = BasicFrameBuilder::new(2).domain("PIXEL").build()?;
let mut wcs = FrameSet::new(Box::new(pixel));
wcs.add_frame(FrameRef::Base, Box::new(pixel_to_sky), Box::new(SkyFrame::new(SkySystem::Icrs)))?;

let mut channel = YamlChan::with_string_sink();
assert_eq!(channel.write(&AnyObject::FrameSet(wcs.clone()))?, 1);
let text = channel.into_string();
assert!(text.contains("!transform/gnomonic-1.2.0"));

let Some(AnyObject::FrameSet(back)) = YamlChan::from_string(&text).read()? else {
    panic!("the document describes a FrameSet");
};
let (lon, lat) = wcs.tran2(&[100.0], &[-50.0], true)?;
let (lon2, lat2) = back.tran2(&[100.0], &[-50.0], true)?;
assert!((lon[0] - lon2[0]).abs() < 1e-12 && (lat[0] - lat2[0]).abs() < 1e-12);
# Ok::<(), starlink_ast::error::AstError>(())
```

The FrameSet read back transforms points as the one written does to the last few bits, since the write merges and simplifies Mappings, each step rounding once more; for a FrameSet from fine pixels to the sky its inverse magnifies that by the reciprocal of the pixel scale.
Two kinds of document written are not read back.
The C library reads only a `wcs`, and the port reads as it does, so the document written for a Frame or a Mapping that is not a FrameSet is refused.
And a FrameSet whose transforms nest more deeply than a read admits, such as a chain of more than about 60 Mappings in series, is refused, where the C library reads it ([`MAX_YAML_WRITE_NESTING`](crate::constants::MAX_YAML_WRITE_NESTING)).

### Storing any Object as YAML (the NATIVE encoding)

ASDF is for exchanging a WCS with other software, GWCS and astropy among them, and so it holds only what those describe: a FrameSet, a Frame or a Mapping of the classes ASDF has, and a write simplifies and rounds as it goes.
The NATIVE encoding is for keeping AST Objects in YAML.
It is the Native dump a [`NativeChannel`](crate::NativeChannel) writes, put into YAML, each item an entry and each Object a mapping tagged with its AST class, so it holds any Object a Native dump holds, and the Object read back has the same Native dump as the one written.
Only AST reads it: the tags and the items are AST's own, not those of a schema other software knows.

Set [YamlEncoding](crate::YamlChan::set_yaml_encoding) to [`YamlEncoding::Native`](crate::YamlEncoding::Native) to write in this encoding.
A read needs no setting: when YamlEncoding is not set, the tags of the document decide, AST tags giving the NATIVE encoding and ASDF tags the ASDF encoding, and the read sets YamlEncoding to the one it used.
A document with neither kind of tag is refused with [`ErrorCode::Badat`](crate::error::ErrorCode::Badat) unless YamlEncoding is set, and so is one whose only tag is that of its root mapping, as a document holding an Object at its root rather than under a key is: the tag of the root mapping does not decide the encoding.
A YamlChan whose YamlEncoding is set reads in that encoding whatever the tags say, so one set to the NATIVE encoding finds no Object in an ASDF document and fails with [`ErrorCode::Notmp`](crate::error::ErrorCode::Notmp).
Here the FrameSet of the last example is written in the NATIVE encoding and read back by a YamlChan whose YamlEncoding is not set:

```rust
use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame, SkySystem};
use starlink_ast::mappings::{Mapping, WcsMap, WcsProjection, ZoomMap};
use starlink_ast::{AnyObject, Channel, NativeChannel, YamlChan, YamlEncoding};

let mut tan = WcsMap::new(2, WcsProjection::Tan, 1, 2)?;
tan.invert();
let pixel_to_sky = ZoomMap::new(2, 1e-5)?.then(Box::new(tan))?;
let pixel = BasicFrameBuilder::new(2).domain("PIXEL").build()?;
let mut wcs = FrameSet::new(Box::new(pixel));
wcs.add_frame(FrameRef::Base, Box::new(pixel_to_sky), Box::new(SkyFrame::new(SkySystem::Icrs)))?;
let wcs = AnyObject::FrameSet(wcs);

let mut channel = YamlChan::with_string_sink();
channel.set_yaml_encoding(YamlEncoding::Native);
assert_eq!(channel.write(&wcs)?, 1);
let text = channel.into_string();
assert!(text.starts_with("%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\nFrameSet: !FrameSet\n"));

let mut channel = YamlChan::from_string(&text);
let Some(back) = channel.read()? else {
    panic!("the document holds an Object");
};
assert_eq!(channel.yaml_encoding(), YamlEncoding::Native);

// The Object read back has the Native dump of the one written.
let native_dump = |object: &AnyObject| -> starlink_ast::error::AstResult<String> {
    let mut channel = NativeChannel::with_string_sink();
    channel.write(object)?;
    Ok(channel.into_string())
};
assert_eq!(native_dump(&back)?, native_dump(&wcs)?);
# Ok::<(), starlink_ast::error::AstError>(())
```

The YAML is written as version 9.7.0 of the C library, built with libyaml, writes it, byte for byte, and read as that version reads it.
Earlier versions have faults in their NATIVE encoding.
Strings are quoted and numbers plain, every double with all its significant digits, so a string that looks like a number stays a string and a finite number keeps its value to the last bit.
The exceptions are those of a Native dump: an infinite value is written but refused on reading, as a [`NativeChannel`](crate::NativeChannel) refuses it, and negative zero is written as zero.
YAML has no comments, so the defaults a Native dump writes as comments are not written, while [Full](crate::ChannelConfig::set_full) decides which `IsA` entries are, as it does in a Native dump.
Unlike Native text, a YamlChan's sink holds one Object: each write is a YAML document of its own, and a read of a stream of several documents fails, as does every read after it, so to save several Objects through one Channel and read them back, use a [`NativeChannel`](crate::NativeChannel).
A read reports the errors a [`NativeChannel`](crate::NativeChannel) reports for the same items, and warns of the items no class reads.
